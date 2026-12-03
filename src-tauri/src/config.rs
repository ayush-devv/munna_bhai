use serde::Deserialize;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Clone, Deserialize)]
pub struct PipelineConfig {
    pub anthropic: AnthropicConfig,
    pub tier: TierConfig,
    pub preprocess: PreprocessConfig,
    pub router: RouterConfig,
    pub timeouts: TimeoutConfig,
    pub prompt: PromptConfig,
    #[serde(default = "default_cache_ttl")]
    pub cache: CacheConfig,
    #[serde(default = "default_db")]
    pub db: DbConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AnthropicConfig {
    pub base_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TierConfig {
    pub fast: TierModel,
    pub balanced: TierModel,
    pub deep: TierModel,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TierModel {
    pub model: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PreprocessConfig {
    pub max_edge_px: u32,
    pub webp_quality: f32,
    pub ocr_timeout_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RouterConfig {
    pub ocr_code_min_braces: u32,
    pub word_count_balanced: u32,
    pub escalate_phrases: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TimeoutConfig {
    pub request_total_ms: u64,
    pub llm_retry_max: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PromptConfig {
    pub system: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CacheConfig {
    pub ttl_secs: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DbConfig {
    pub purge_days: u32,
}

fn default_cache_ttl() -> CacheConfig {
    CacheConfig { ttl_secs: 1800 }
}

fn default_db() -> DbConfig {
    DbConfig { purge_days: 7 }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("parse: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("missing pipeline.toml")]
    NotFound,
}

pub fn pipeline_path() -> PathBuf {
    if let Ok(p) = std::env::var("SCREEN_ASSISTANT_CONFIG") {
        return PathBuf::from(p);
    }
  // Dev: screen-assistant/config/pipeline.toml relative to CWD or manifest dir
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .map(|p| p.join("config/pipeline.toml"))
        .unwrap_or_else(|| PathBuf::from("config/pipeline.toml"))
}

pub fn load_pipeline(path: &Path) -> Result<PipelineConfig, ConfigError> {
    if !path.exists() {
        return Err(ConfigError::NotFound);
    }
    let raw = std::fs::read_to_string(path)?;
    let cfg: PipelineConfig = toml::from_str(&raw)?;
    Ok(cfg)
}

pub fn allowed_anthropic_host(cfg: &PipelineConfig) -> Result<String, ConfigError> {
    let url = url::Url::parse(&cfg.anthropic.base_url).map_err(|_| ConfigError::NotFound)?;
    url.host_str()
        .map(str::to_string)
        .ok_or(ConfigError::NotFound)
}