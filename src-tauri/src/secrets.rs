use keyring::Entry;
use std::env;
use tracing::warn;

const SERVICE: &str = "screen-assistant";
const USER: &str = "anthropic-api-key";

pub fn load_api_key() -> Option<String> {
    if let Ok(entry) = Entry::new(SERVICE, USER) {
        if let Ok(key) = entry.get_password() {
            if !key.is_empty() {
                return Some(key);
            }
        }
    }
    if let Ok(key) = env::var("ANTHROPIC_API_KEY") {
        if let Ok(entry) = Entry::new(SERVICE, USER) {
            if let Err(e) = entry.set_password(&key) {
                warn!(?e, "keyring save failed");
            }
        }
        return Some(key);
    }
    None
}