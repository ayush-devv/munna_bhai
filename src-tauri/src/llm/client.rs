use reqwest::Client;
use std::time::Duration;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::config::PipelineConfig;
use crate::config::{allowed_anthropic_host, ConfigError};
use crate::llm::prompt::build_messages_body;
use crate::llm::stream::stream_messages;
use crate::llm::{TokenEvent, Tier};
use crate::preprocess::Prepared;
use crate::router::Tier as RouteTier;
use crate::store::session::Turn;
use uuid::Uuid;

#[derive(Clone)]
pub struct LlmClient {
    http: Client,
    api_key: String,
    messages_url: String,
}

#[derive(Debug, Error)]
pub enum ClientBuildError {
    #[error("config: {0}")]
    Config(#[from] ConfigError),
    #[error("missing api key")]
    NoKey,
}

impl LlmClient {
    pub fn build(cfg: &PipelineConfig, api_key: String) -> Result<Self, ClientBuildError> {
        allowed_anthropic_host(cfg)?;
        if api_key.is_empty() {
            return Err(ClientBuildError::NoKey);
        }
        let host = cfg.anthropic.base_url.trim_end_matches('/');
        let http = Client::builder()
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .expect("http client");
        Ok(Self {
            http,
            api_key,
            messages_url: format!("{host}/v1/messages"),
        })
    }

    pub fn spawn_stream(
        &self,
        cfg: &PipelineConfig,
        prepared: &Prepared,
        history: &[Turn],
        user_note: &str,
        tier: RouteTier,
        req_id: Uuid,
        cancel: CancellationToken,
    ) -> tokio::sync::mpsc::Receiver<TokenEvent> {
        let model = tier.model(cfg).to_string();
        let body = build_messages_body(cfg, prepared, history, user_note, &model, true);
        stream_messages(
            &self.http,
            &self.messages_url,
            &self.api_key,
            body,
            req_id,
            model,
            cancel,
        )
    }
}

// silence unused import if Tier re-export unused
type Tier = RouteTier;