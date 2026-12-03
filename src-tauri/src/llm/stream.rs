use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use reqwest::{Client, Response, StatusCode};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::llm::sse::SseParser;
use crate::llm::{LlmError, LlmRequest, TokenEvent, Usage};

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
const MAX_RETRY_AFTER: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct HttpTarget {
    pub client: Client,
    pub url: String,
    pub api_key: String,
    pub retry_max: u32,
    pub idle: Duration,
}

pub fn spawn(
    target: HttpTarget,
    req: LlmRequest,
    cancel: CancellationToken,
) -> mpsc::Receiver<TokenEvent> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let started = Instant::now();
        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err(LlmError::Cancelled),
            r = send_with_retry(&target, &req.body, &cancel) => r,
        };
        let resp = match outcome {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(TokenEvent::Error(e)).await;
                return;
            }
        };
        if tx
            .send(TokenEvent::Start {
                model: req.model.clone(),
            })
            .await
            .is_err()
        {
            return;
        }
        let terminal = read_stream(resp, &tx, &cancel, target.idle, started).await;
        let _ = tx.send(terminal).await;
    });
    rx
}

async fn send_with_retry(
    t: &HttpTarget,
    body: &Value,
    cancel: &CancellationToken,
) -> Result<Response, LlmError> {
    let mut attempt = 0u32;
    loop {
        let result = t
            .client
            .post(&t.url)
            .header("x-api-key", &t.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .json(body)
            .send()
            .await;
        let (err, retry_after) = match result {
            Ok(resp) if resp.status().is_success() => return Ok(resp),
            Ok(resp) => {
                let ra = retry_after(&resp);
                (classify_status(resp).await, ra)
            }
            Err(e) => (classify_transport(&e), None),
        };
        if !err.auto_retryable() || attempt >= t.retry_max {
            return Err(err);
        }
        let wait = retry_after
            .unwrap_or_else(|| backoff(attempt))
            .min(MAX_RETRY_AFTER);
        debug!(attempt, ?wait, kind = err.kind(), "retrying request");
        tokio::select! {
            _ = cancel.cancelled() => return Err(LlmError::Cancelled),
            _ = tokio::time::sleep(wait) => {}
        }
        attempt += 1;
    }
}

/// 0.5s, 1s, 2s, … with ±20% jitter.
pub fn backoff(attempt: u32) -> Duration {
    let base_ms = 500u64.saturating_mul(1u64 << attempt.min(6));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0) as u64;
    let jitter_pct = (nanos % 41) as i64 - 20; // -20..=20
    let ms = base_ms as i64 + base_ms as i64 * jitter_pct / 100;
    Duration::from_millis(ms.max(1) as u64)
}

fn retry_after(resp: &Response) -> Option<Duration> {
    resp.headers()
        .get("retry-after")?
        .to_str()
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map(Duration::from_secs_f64)
}

fn classify_transport(e: &reqwest::Error) -> LlmError {
    if e.is_connect() || e.is_timeout() {
        LlmError::Offline
    } else {
        LlmError::Other(e.to_string())
    }
}

async fn classify_status(resp: Response) -> LlmError {
    let status = resp.status();
    let message = resp
        .json::<Value>()
        .await
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| status.to_string());
    classify(status, message)
}

pub fn classify(status: StatusCode, message: String) -> LlmError {
    match status.as_u16() {
        401 | 403 => LlmError::Auth,
        429 => LlmError::RateLimit,
        529 => LlmError::Overloaded,
        400 | 404 | 413 | 422 => LlmError::BadRequest(message),
        s @ 500..=599 => LlmError::Server(s),
        _ => LlmError::Other(message),
    }
}

async fn read_stream(
    resp: Response,
    tx: &mpsc::Sender<TokenEvent>,
    cancel: &CancellationToken,
    idle: Duration,
    started: Instant,
) -> TokenEvent {
    let mut bytes = resp.bytes_stream();
    let mut parser = SseParser::default();
    let mut usage = Usage::default();
    let mut ttft_ms: Option<u64> = None;

    loop {
        let next = tokio::select! {
            _ = cancel.cancelled() => return TokenEvent::Error(LlmError::Cancelled),
            n = tokio::time::timeout(idle, bytes.next()) => n,
        };
        let chunk = match next {
            Err(_) => return TokenEvent::Error(LlmError::Stalled),
            Ok(None) => {
                return TokenEvent::Error(LlmError::Other(
                    "stream ended before message_stop".into(),
                ))
            }
            Ok(Some(Err(e))) => return TokenEvent::Error(LlmError::Other(e.to_string())),
            Ok(Some(Ok(c))) => c,
        };
        for ev in parser.push(&chunk) {
            let Ok(json) = serde_json::from_str::<Value>(&ev.data) else {
                continue;
            };
            match apply_event(&json, &mut usage) {
                Parsed::Text(t) => {
                    ttft_ms.get_or_insert_with(|| started.elapsed().as_millis() as u64);
                    if tx.send(TokenEvent::Delta(t)).await.is_err() {
                        return TokenEvent::Error(LlmError::Cancelled);
                    }
                }
                Parsed::Stop => {
                    return TokenEvent::Done {
                        usage,
                        ttft_ms: ttft_ms.unwrap_or(0),
                        total_ms: started.elapsed().as_millis() as u64,
                    }
                }
                Parsed::Error(e) => return TokenEvent::Error(e),
                Parsed::Nothing => {}
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Parsed {
    Text(String),
    Stop,
    Error(LlmError),
    Nothing,
}

/// Applies one Messages-API stream event. Usage arrives in two parts:
/// input/cache counts in `message_start`, output count in `message_delta`.
pub fn apply_event(json: &Value, usage: &mut Usage) -> Parsed {
    match json["type"].as_str().unwrap_or("") {
        "message_start" => {
            let u = &json["message"]["usage"];
            usage.input_tokens = u["input_tokens"].as_u64().unwrap_or(0);
            usage.cache_read_input_tokens = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
            Parsed::Nothing
        }
        "content_block_delta" => match json["delta"]["type"].as_str() {
            Some("text_delta") => json["delta"]["text"]
                .as_str()
                .map(|t| Parsed::Text(t.to_string()))
                .unwrap_or(Parsed::Nothing),
            _ => Parsed::Nothing,
        },
        "message_delta" => {
            if let Some(o) = json["usage"]["output_tokens"].as_u64() {
                usage.output_tokens = o;
            }
            Parsed::Nothing
        }
        "message_stop" => Parsed::Stop,
        "error" => {
            let msg = json["error"]["message"]
                .as_str()
                .unwrap_or("stream error")
                .to_string();
            let e = match json["error"]["type"].as_str() {
                Some("overloaded_error") => LlmError::Overloaded,
                Some("rate_limit_error") => LlmError::RateLimit,
                Some("api_error") => LlmError::Server(500),
                _ => LlmError::Other(msg),
            };
            warn!(kind = e.kind(), "error event mid-stream");
            Parsed::Error(e)
        }
        _ => Parsed::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn usage_split_across_events() {
        let mut u = Usage::default();
        apply_event(
            &json!({"type":"message_start","message":{"usage":{"input_tokens":120,"cache_read_input_tokens":100,"output_tokens":1}}}),
            &mut u,
        );
        apply_event(
            &json!({"type":"message_delta","usage":{"output_tokens":42}}),
            &mut u,
        );
        assert_eq!(
            u,
            Usage {
                input_tokens: 120,
                output_tokens: 42,
                cache_read_input_tokens: 100
            }
        );
    }

    #[test]
    fn text_and_stop() {
        let mut u = Usage::default();
        assert_eq!(
            apply_event(
                &json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}),
                &mut u
            ),
            Parsed::Text("hi".into())
        );
        assert_eq!(
            apply_event(&json!({"type":"message_stop"}), &mut u),
            Parsed::Stop
        );
        assert_eq!(
            apply_event(&json!({"type":"ping"}), &mut u),
            Parsed::Nothing
        );
    }

    #[test]
    fn status_mapping() {
        assert_eq!(
            classify(StatusCode::from_u16(529).unwrap(), String::new()),
            LlmError::Overloaded
        );
        assert_eq!(
            classify(StatusCode::TOO_MANY_REQUESTS, String::new()),
            LlmError::RateLimit
        );
        assert_eq!(
            classify(StatusCode::UNAUTHORIZED, String::new()),
            LlmError::Auth
        );
        assert!(matches!(
            classify(StatusCode::BAD_REQUEST, "m".into()),
            LlmError::BadRequest(_)
        ));
        assert!(!LlmError::BadRequest(String::new()).auto_retryable());
        assert!(LlmError::Overloaded.auto_retryable());
    }

    #[test]
    fn backoff_grows_with_jitter_bounds() {
        for (a, base) in [(0u32, 500u64), (1, 1000), (2, 2000)] {
            let ms = backoff(a).as_millis() as u64;
            assert!(
                ms >= base * 8 / 10 && ms <= base * 12 / 10,
                "attempt {a}: {ms}"
            );
        }
    }
}
