pub mod client;
pub mod prompt;
pub mod stream;

use serde::Serialize;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Default)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("auth")]
    Auth,
    #[error("rate limit")]
    RateLimit,
    #[error("offline")]
    Offline,
    #[error("server")]
    Server,
    #[error("cancelled")]
    Cancelled,
    #[error("parse: {0}")]
    Parse(String),
    #[error("other: {0}")]
    Other(String),
}

#[derive(Debug, Clone)]
pub enum TokenEvent {
    Start {
        req_id: Uuid,
        model: String,
    },
    Delta(String),
    Done(Usage),
    Error(LlmError),
}