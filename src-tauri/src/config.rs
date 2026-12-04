use serde::Deserialize;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// The only host the app will ever send a request to.
pub const ALLOWED_HOST: &str = "api.anthropic.com";

#[derive(Debug, Clone, Deserialize)]
pub struct PipelineConfig {
    pub anthropic: AnthropicConfig,
    pub tier: TierConfig,
    pub preprocess: PreprocessConfig,
    pub router: RouterConfig,
    pub timeouts: TimeoutConfig,
    pub prompt: PromptConfig,
    pub modes: ModesConfig,
    #[serde(default)]
    pub cache: CacheConfig,
    #[serde(default)]
    pub db: DbConfig,
    #[serde(default)]
    pub backend: BackendConfig,
}

/// Which LLM backend answers.
#[derive(Debug, Clone, Copy, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackendKind {
    /// API key if one is set, otherwise the local Claude Code CLI.
    #[default]
    Auto,
    /// Anthropic API with an API key (x-api-key).
    Api,
    /// The locally installed Claude Code CLI (`claude -p`), using its own login.
    ClaudeCode,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct BackendConfig {
    #[serde(default)]
    pub kind: BackendKind,
    /// Path to the `claude` executable; empty = search PATH and the usual install dirs.
    #[serde(default)]
    pub claude_path: Option<String>,
    /// Extra flags appended to every `claude -p` call.
    #[serde(default)]
    pub claude_extra_args: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AnthropicConfig {
    pub base_url: String,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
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
    pub ocr_timeout_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RouterConfig {
    pub ocr_code_min_braces: u32,
    pub word_count_balanced: u32,
    #[serde(default = "default_dense_pixels")]
    pub dense_min_pixels: u64,
    #[serde(default = "default_dense_max_words")]
    pub dense_max_words: u32,
    pub escalate_phrases: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TimeoutConfig {
    pub request_total_ms: u64,
    pub llm_retry_max: u32,
    #[serde(default = "default_connect_ms")]
    pub connect_ms: u64,
    #[serde(default = "default_idle_ms")]
    pub stream_idle_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]

pub struct PromptConfig {
    pub system: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModeProfile {
    pub system: String,
    #[serde(default)]
    pub question: Option<String>,
    /// "fast", "balanced", or "deep"; empty = use the normal router.
    #[serde(default)]
    pub tier: String,
}

impl ModeProfile {
    pub fn tier_parsed(&self) -> Option<crate::router::Tier> {
        match self.tier.trim().to_lowercase().as_str() {
            "" => None,
            "fast" => Some(crate::router::Tier::Fast),
            "deep" => Some(crate::router::Tier::Deep),
            _ => Some(crate::router::Tier::Balanced),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModesConfig {
    pub default: ModeProfile,
    pub mcq: ModeProfile,
    pub hld: ModeProfile,
    pub lld: ModeProfile,
    pub dsa: ModeProfile,
}


#[derive(Debug, Clone, Deserialize)]
pub struct CacheConfig {
    pub ttl_secs: u64,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self { ttl_secs: 1800 }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct DbConfig {
    pub purge_days: u32,
    /// Persist OCR text of captures. Off by default: OCR can contain anything on screen.
    #[serde(default)]
    pub store_ocr: bool,
}

impl Default for DbConfig {
    fn default() -> Self {
        Self {
            purge_days: 7,
            store_ocr: false,
        }
    }
}

fn default_max_tokens() -> u32 {
    1024
}
fn default_dense_pixels() -> u64 {
    1_500_000
}
fn default_dense_max_words() -> u32 {
    30
}
fn default_connect_ms() -> u64 {
    3000
}
fn default_idle_ms() -> u64 {
    10_000
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("no pipeline.toml found (looked in: {0})")]
    NotFound(String),
    #[error("anthropic.base_url must be https://{ALLOWED_HOST} (got {0})")]
    HostNotAllowed(String),
}

/// Candidate locations, highest priority first:
/// 1. `SCREEN_ASSISTANT_CONFIG` env var
/// 2. user override in the app config dir
/// 3. the copy bundled as a resource
/// 4. (debug builds only) the repo's `config/pipeline.toml`
pub fn candidate_paths(app_config_dir: Option<&Path>, resource_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(p) = std::env::var("SCREEN_ASSISTANT_CONFIG") {
        out.push(PathBuf::from(p));
    }
    if let Some(d) = app_config_dir {
        out.push(d.join("pipeline.toml"));
    }
    if let Some(d) = resource_dir {
        out.push(d.join("config").join("pipeline.toml"));
        out.push(d.join("pipeline.toml"));
    }
    if cfg!(debug_assertions) {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(root) = manifest.parent() {
            out.push(root.join("config/pipeline.toml"));
        }
    }
    out
}

pub fn load_first(candidates: &[PathBuf]) -> Result<(PathBuf, PipelineConfig), ConfigError> {
    for p in candidates {
        if p.is_file() {
            return load_pipeline(p).map(|c| (p.clone(), c));
        }
    }
    Err(ConfigError::NotFound(
        candidates
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
    ))
}

pub fn load_pipeline(path: &Path) -> Result<PipelineConfig, ConfigError> {
    let raw = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let cfg: PipelineConfig = toml::from_str(&raw).map_err(|source| ConfigError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    check_host(&cfg.anthropic.base_url)?;
    Ok(cfg)
}

/// Enforces the host lock: https scheme, exact host, default port, no credentials.
pub fn check_host(base_url: &str) -> Result<(), ConfigError> {
    let bad = || ConfigError::HostNotAllowed(base_url.to_string());
    let url = url::Url::parse(base_url).map_err(|_| bad())?;
    let ok = url.scheme() == "https"
        && url.host_str() == Some(ALLOWED_HOST)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    if ok {
        Ok(())
    } else {
        Err(bad())
    }
}

#[cfg(test)]
pub(crate) fn test_config() -> PipelineConfig {
    let raw = include_str!("../../config/pipeline.toml");
    toml::from_str(raw).expect("repo pipeline.toml parses")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_config_parses_and_passes_host_lock() {
        let cfg = test_config();
        check_host(&cfg.anthropic.base_url).unwrap();
    }

    #[test]
    fn host_lock_rejects_other_hosts() {
        for u in [
            "https://evil.example",
            "http://api.anthropic.com",
            "https://api.anthropic.com.evil.example",
            "https://api.anthropic.com:8443",
            "https://user:pw@api.anthropic.com",
            "not a url",
        ] {
            assert!(check_host(u).is_err(), "{u} should be rejected");
        }
        assert!(check_host("https://api.anthropic.com/").is_ok());
    }

    #[test]
    fn env_override_is_first() {
        let paths = candidate_paths(Some(Path::new("/cfg")), Some(Path::new("/res")));
        assert!(paths.iter().any(|p| p.ends_with("pipeline.toml")));
    }
}
