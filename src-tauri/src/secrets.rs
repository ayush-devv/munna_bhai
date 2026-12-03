use keyring::Entry;
use tracing::{info, warn};

const SERVICE: &str = "screen-assistant";
const USER: &str = "anthropic-api-key";
const ENV: &str = "ANTHROPIC_API_KEY";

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
    let stored = keychain_get();
    let env = std::env::var(ENV)
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty());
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

fn keychain_get() -> Option<String> {
    Entry::new(SERVICE, USER)
        .and_then(|e| e.get_password())
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}
