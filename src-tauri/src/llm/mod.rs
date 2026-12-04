pub mod claude_cli;
pub mod client;
pub mod prompt;
pub mod sse;
pub mod stream;

use serde::Serialize;
use serde_json::Value;
use thiserror::Error;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, Serialize, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
}

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum LlmError {
    #[error("API key rejected")]
    Auth,
    #[error("rate limited")]
    RateLimit,
    #[error("API overloaded")]
    Overloaded,
    #[error("network unavailable")]
    Offline,
    #[error("server error ({0})")]
    Server(u16),
    #[error("stream stalled")]
    Stalled,
    #[error("cancelled")]
    Cancelled,
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("{0}")]
    Other(String),
}

impl LlmError {
    /// Stable machine-readable kind sent to the UI.
    pub fn kind(&self) -> &'static str {
        match self {
            LlmError::Auth => "auth",
            LlmError::RateLimit => "rate_limit",
            LlmError::Overloaded => "overloaded",
            LlmError::Offline => "offline",
            LlmError::Server(_) => "server",
            LlmError::Stalled => "stalled",
            LlmError::Cancelled => "cancelled",
            LlmError::BadRequest(_) => "bad_request",
            LlmError::Other(_) => "error",
        }
    }

    /// Whether pressing the hotkey again could reasonably succeed.
    pub fn user_retryable(&self) -> bool {
        matches!(
            self,
            LlmError::RateLimit
                | LlmError::Overloaded
                | LlmError::Server(_)
                | LlmError::Stalled
                | LlmError::Offline
                | LlmError::Other(_)
        )
    }

    /// Whether the client may retry automatically (only before any byte was streamed).
    pub fn auto_retryable(&self) -> bool {
        matches!(
            self,
            LlmError::RateLimit | LlmError::Overloaded | LlmError::Server(_) | LlmError::Offline
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenEvent {
    Start {
        model: String,
    },
    Delta(String),
    Done {
        usage: Usage,
        ttft_ms: u64,
        total_ms: u64,
    },
    Error(LlmError),
}

/// A fully-built Messages API request.
#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub model: String,
    pub body: Value,
}

/// Seam between the orchestrator and the network, so the actor can be tested with a scripted mock.
/// Implementations must send exactly one terminal event (`Done` or `Error`) unless cancelled,
/// and must stop promptly when `cancel` fires.
pub trait LlmBackend: Send + Sync {
    fn spawn_stream(
        &self,
        req: LlmRequest,
        cancel: CancellationToken,
    ) -> mpsc::Receiver<TokenEvent>;
}

#[cfg(any(test, feature = "proctor-lab"))]
pub mod mock {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    /// One scripted step of a mock stream.
    #[derive(Clone, Debug)]
    pub enum Step {
        Ev(TokenEvent),
        Sleep(Duration),
        /// Never finish (until cancelled).
        Hang,
    }

    /// Plays scripts in order (one per request); the last script repeats.
    pub struct MockLlm {
        scripts: Mutex<Vec<Vec<Step>>>,
        pub requests: Mutex<Vec<LlmRequest>>,
    }

    impl MockLlm {
        pub fn new(scripts: Vec<Vec<Step>>) -> Self {
            Self {
                scripts: Mutex::new(scripts),
                requests: Mutex::new(Vec::new()),
            }
        }

        pub fn answer(text: &str) -> Vec<Step> {
            vec![
                Step::Ev(TokenEvent::Start {
                    model: "mock".into(),
                }),
                Step::Ev(TokenEvent::Delta(text.into())),
                Step::Ev(TokenEvent::Done {
                    usage: Usage::default(),
                    ttft_ms: 1,
                    total_ms: 2,
                }),
            ]
        }

        pub fn models(&self) -> Vec<String> {
            self.requests
                .lock()
                .unwrap()
                .iter()
                .map(|r| r.model.clone())
                .collect()
        }
    }

    impl LlmBackend for MockLlm {
        fn spawn_stream(
            &self,
            req: LlmRequest,
            cancel: CancellationToken,
        ) -> mpsc::Receiver<TokenEvent> {
            self.requests.lock().unwrap().push(req);
            let script = {
                let mut s = self.scripts.lock().unwrap();
                if s.len() > 1 {
                    s.remove(0)
                } else {
                    s.first().cloned().unwrap_or_default()
                }
            };
            let (tx, rx) = mpsc::channel(16);
            tokio::spawn(async move {
                for step in script {
                    match step {
                        Step::Ev(ev) => {
                            if cancel.is_cancelled() || tx.send(ev).await.is_err() {
                                return;
                            }
                        }
                        Step::Sleep(d) => {
                            tokio::select! {
                                _ = cancel.cancelled() => {
                                    let _ = tx.send(TokenEvent::Error(LlmError::Cancelled)).await;
                                    return;
                                }
                                _ = tokio::time::sleep(d) => {}
                            }
                        }
                        Step::Hang => {
                            cancel.cancelled().await;
                            let _ = tx.send(TokenEvent::Error(LlmError::Cancelled)).await;
                            return;
                        }
                    }
                }
            });
            rx
        }
    }
}
