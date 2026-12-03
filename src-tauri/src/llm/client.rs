use std::time::Duration;

use reqwest::{redirect, Client};
use thiserror::Error;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::config::{check_host, ConfigError, PipelineConfig};
use crate::llm::stream::{self, HttpTarget};
use crate::llm::{LlmBackend, LlmRequest, TokenEvent};

/// Production backend: HTTPS-only client pinned to the allowed Anthropic host.
pub struct LlmClient {
    target: HttpTarget,
}

#[derive(Debug, Error)]
pub enum ClientBuildError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("missing API key")]
    NoKey,
    #[error("http client: {0}")]
    Http(#[from] reqwest::Error),
}

impl LlmClient {
    pub fn build(cfg: &PipelineConfig, api_key: String) -> Result<Self, ClientBuildError> {
        check_host(&cfg.anthropic.base_url)?;
        if api_key.trim().is_empty() {
            return Err(ClientBuildError::NoKey);
        }
        let http = Client::builder()
            .https_only(true)
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_millis(cfg.timeouts.connect_ms))
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_keepalive(Duration::from_secs(30))
            .build()?;
        let base = cfg.anthropic.base_url.trim_end_matches('/');
        Ok(Self {
            target: HttpTarget {
                client: http,
                url: format!("{base}/v1/messages"),
                api_key: api_key.trim().to_string(),
                retry_max: cfg.timeouts.llm_retry_max,
                idle: Duration::from_millis(cfg.timeouts.stream_idle_ms),
            },
        })
    }
}

impl LlmBackend for LlmClient {
    fn spawn_stream(
        &self,
        req: LlmRequest,
        cancel: CancellationToken,
    ) -> mpsc::Receiver<TokenEvent> {
        stream::spawn(self.target.clone(), req, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_config;
    use crate::llm::LlmError;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn build_rejects_foreign_host_and_empty_key() {
        let mut cfg = test_config();
        assert!(matches!(
            LlmClient::build(&cfg, "  ".into()),
            Err(ClientBuildError::NoKey)
        ));
        cfg.anthropic.base_url = "https://evil.example".into();
        assert!(matches!(
            LlmClient::build(&cfg, "k".into()),
            Err(ClientBuildError::Config(_))
        ));
    }

    /// Tiny HTTP/1.1 server: serves `responses[i]` for the i-th connection (last one repeats).
    async fn serve(responses: Vec<String>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let i = h.fetch_add(1, Ordering::SeqCst);
                let resp = responses[i.min(responses.len() - 1)].clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 64 * 1024];
                    let _ = sock.read(&mut buf).await;
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        (format!("http://{addr}/v1/messages"), hits)
    }

    fn http(status: &str, extra: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {}\r\n{extra}\r\n{body}",
            body.len()
        )
    }

    fn sse_ok() -> String {
        let body = concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":7}}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":3}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        );
        http("200 OK", "content-type: text/event-stream\r\n", body)
    }

    fn target(url: String) -> HttpTarget {
        HttpTarget {
            client: Client::new(),
            url,
            api_key: "test".into(),
            retry_max: 3,
            idle: Duration::from_secs(2),
        }
    }

    async fn collect(mut rx: mpsc::Receiver<TokenEvent>) -> Vec<TokenEvent> {
        let mut v = Vec::new();
        while let Some(e) = rx.recv().await {
            v.push(e);
        }
        v
    }

    fn req() -> LlmRequest {
        LlmRequest {
            model: "m".into(),
            body: json!({}),
        }
    }

    #[tokio::test]
    async fn retries_429_then_succeeds() {
        let r429 = http("429 Too Many Requests", "retry-after: 0\r\n", "{}");
        let (url, hits) = serve(vec![r429.clone(), r429, sse_ok()]).await;
        let evs = collect(stream::spawn(target(url), req(), CancellationToken::new())).await;
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        assert_eq!(evs[1], TokenEvent::Delta("Hello".into()));
        match evs.last().unwrap() {
            TokenEvent::Done { usage, .. } => {
                assert_eq!((usage.input_tokens, usage.output_tokens), (7, 3));
            }
            e => panic!("expected Done, got {e:?}"),
        }
    }

    #[tokio::test]
    async fn bad_request_is_not_retried() {
        let body = r#"{"error":{"type":"invalid_request_error","message":"bad model"}}"#;
        let (url, hits) = serve(vec![http("400 Bad Request", "", body)]).await;
        let evs = collect(stream::spawn(target(url), req(), CancellationToken::new())).await;
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(
            evs,
            vec![TokenEvent::Error(LlmError::BadRequest("bad model".into()))]
        );
    }

    #[tokio::test]
    async fn truncated_stream_is_an_error_not_done() {
        let body = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{}}}\n\n";
        let (url, _) = serve(vec![http(
            "200 OK",
            "content-type: text/event-stream\r\n",
            body,
        )])
        .await;
        let evs = collect(stream::spawn(target(url), req(), CancellationToken::new())).await;
        assert!(matches!(
            evs.last(),
            Some(TokenEvent::Error(LlmError::Other(_)))
        ));
    }

    #[tokio::test]
    async fn cancel_stops_a_stalled_stream() {
        // Headers only, then silence: the body never arrives.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n")
                .await;
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        let cancel = CancellationToken::new();
        let rx = stream::spawn(
            target(format!("http://{addr}/v1/messages")),
            req(),
            cancel.clone(),
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel();
        let evs = tokio::time::timeout(Duration::from_secs(1), collect(rx))
            .await
            .expect("stops promptly");
        assert_eq!(evs.last(), Some(&TokenEvent::Error(LlmError::Cancelled)));
    }
}
