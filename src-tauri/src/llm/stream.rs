use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use std::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::llm::{LlmError, TokenEvent, Usage};
use uuid::Uuid;

pub async fn stream_messages(
    client: &Client,
    url: &str,
    api_key: &str,
    body: Value,
    req_id: Uuid,
    model: String,
    cancel: CancellationToken,
) -> tokio::sync::mpsc::Receiver<TokenEvent> {
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    let client = client.clone();
    let url = url.to_string();
    let api_key = api_key.to_string();

    tokio::spawn(async move {
        if cancel.is_cancelled() {
            let _ = tx.send(TokenEvent::Error(LlmError::Cancelled)).await;
            return;
        }
        let _ = tx
            .send(TokenEvent::Start {
                req_id,
                model: model.clone(),
            })
            .await;

        let res = match client
            .post(&url)
            .header("x-api-key", &api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let kind = if e.is_connect() {
                    LlmError::Offline
                } else {
                    LlmError::Other(e.to_string())
                };
                let _ = tx.send(TokenEvent::Error(kind)).await;
                return;
            }
        };

        if !res.status().is_success() {
            let kind = match res.status().as_u16() {
                401 | 403 => LlmError::Auth,
                429 => LlmError::RateLimit,
                500..=599 => LlmError::Server,
                _ => LlmError::Other(format!("http {}", res.status())),
            };
            let _ = tx.send(TokenEvent::Error(kind)).await;
            return;
        }

        let mut stream = res.bytes_stream();
        let mut buffer = String::new();
        let start = Instant::now();

        while let Some(chunk) = stream.next().await {
            if cancel.is_cancelled() {
                let _ = tx.send(TokenEvent::Error(LlmError::Cancelled)).await;
                return;
            }
            let chunk = match chunk {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx
                        .send(TokenEvent::Error(LlmError::Other(e.to_string())))
                        .await;
                    return;
                }
            };
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(idx) = buffer.find("\n\n") {
                let event_block = buffer[..idx].to_string();
                buffer = buffer[idx + 2..].to_string();
                for line in event_block.lines() {
                    if let Some(data) = line.strip_prefix("data: ") {
                        if data == "[DONE]" {
                            continue;
                        }
                        let Ok(json): Result<Value, _> = serde_json::from_str(data) else {
                            continue;
                        };
                        if json["type"] == "content_block_delta" {
                            if let Some(text) = json["delta"]["text"].as_str() {
                                let _ = tx.send(TokenEvent::Delta(text.to_string())).await;
                            }
                        } else if json["type"] == "message_delta" {
                            let usage = Usage {
                                input_tokens: json["usage"]["input_tokens"].as_u64().unwrap_or(0),
                                output_tokens: json["usage"]["output_tokens"].as_u64().unwrap_or(0),
                            };
                            let _ = tx.send(TokenEvent::Done(usage)).await;
                            let _ = start; // ttft tracked in orchestrator
                            return;
                        } else if json["type"] == "error" {
                            let _ = tx
                                .send(TokenEvent::Error(LlmError::Other(
                                    json["error"]["message"]
                                        .as_str()
                                        .unwrap_or("error")
                                        .to_string(),
                                )))
                                .await;
                            return;
                        }
                    }
                }
            }
        }
        let _ = tx
            .send(TokenEvent::Done(Usage {
                input_tokens: 0,
                output_tokens: 0,
            }))
            .await;
        warn!("stream ended without message_delta");
    });

    rx
}