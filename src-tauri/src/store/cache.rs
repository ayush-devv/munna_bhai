use moka::sync::Cache;
use std::time::Duration;

/// The best known answer for an exact screen content (keyed by `Prepared::hash`).
/// Escalated / verify answers overwrite cheaper ones; follow-ups are never cached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedAnswer {
    pub model: String,
    pub text: String,
}

pub struct AnswerCache {
    inner: Cache<u64, CachedAnswer>,
}

impl AnswerCache {
    pub fn new(ttl_secs: u64) -> Self {
        Self {
            inner: Cache::builder()
                .time_to_live(Duration::from_secs(ttl_secs))
                .max_capacity(256)
                .build(),
        }
    }

    pub fn get(&self, key: u64) -> Option<CachedAnswer> {
        self.inner.get(&key)
    }

    pub fn put(&self, key: u64, answer: CachedAnswer) {
        self.inner.insert(key, answer);
    }

    pub fn evict(&self, key: u64) {
        self.inner.invalidate(&key);
    }
}
