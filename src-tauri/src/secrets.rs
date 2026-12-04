use keyring::Entry;
use tracing::{info, warn};

const SERVICE: &str = "screen-assistant";
const USER: &str = "anthropic-api-key";
const ENV: &str = "ANTHROPIC_API_KEY";

/// Anthropic API keys look like `sk-ant-…` but exclude Claude Code OAuth (`sk-ant-oat…`).
pub fn looks_like_anthropic_api_key(key: &str) -> bool {
    let key = key.trim();
    key.starts_with("sk-ant-")
        && !key.starts_with("sk-ant-oat")
        && key.len() > 20
        && key.is_ascii()
        && !key.contains(char::is_whitespace)
}

pub fn is_claude_code_login_token(key: &str) -> bool {
    key.trim().starts_with("sk-ant-oat")
}

/// Where the key in use came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Env,
    Keychain,
}

impl KeySource {
    pub fn as_str(self) -> &'static str {
        match self {
            KeySource::Env => "env",
            KeySource::Keychain => "keychain",
        }
    }
}

/// Resolution: env var wins for this session (useful for dev/CI); otherwise the keychain.
/// An env key is saved to the keychain only when the keychain is empty — never overwrites.
pub fn load_api_key() -> Option<(String, KeySource)> {
    if let Some(s) = keychain_get() {
        if !looks_like_anthropic_api_key(&s) {
            warn!(
                "keychain value is not an Anthropic API key (Claude Code tokens belong in `claude login`); removing it"
            );
            if let Err(e) = delete_api_key() {
                warn!(%e, "could not remove bad keychain entry");
            }
        }
    }
    let stored = keychain_get().filter(|k| looks_like_anthropic_api_key(k));
    let env = std::env::var(ENV)
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .filter(|k| {
            if looks_like_anthropic_api_key(k) {
                return true;
            }
            warn!("{ENV} is not a valid Anthropic API key; ignoring it this session");
            false
        });
    match (env, stored) {
        (Some(e), Some(s)) => {
            if e != s {
                warn!("{ENV} differs from the keychain key; using {ENV} for this session");
            }
            Some((e, KeySource::Env))
        }
        (Some(e), None) => {
            match store_api_key(&e) {
                Ok(()) => info!("saved {ENV} to the OS keychain"),
                Err(err) => warn!(%err, "could not save key to keychain"),
            }
            Some((e, KeySource::Env))
        }
        (None, Some(s)) => Some((s, KeySource::Keychain)),
        (None, None) => None,
    }
}

pub fn store_api_key(key: &str) -> Result<(), keyring::Error> {
    Entry::new(SERVICE, USER)?.set_password(key)
}

pub fn delete_api_key() -> Result<(), keyring::Error> {
    Entry::new(SERVICE, USER)?.delete_credential()
}

fn keychain_get() -> Option<String> {
    Entry::new(SERVICE, USER)
        .and_then(|e| e.get_password())
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_shape() {
        let api = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz";
        assert!(looks_like_anthropic_api_key(api));
        assert!(!looks_like_anthropic_api_key("sk-ant-oat-something-long-enough-here"));
        assert!(!looks_like_anthropic_api_key("sk-ant-short"));
    }
}
