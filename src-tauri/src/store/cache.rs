use moka::sync::Cache;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct CachedAnswer {
    pub model: String,
    pub text: String,
    pub read_line: String,
}

pub struct AnswerCache {
    inner: Cache<u64, CachedAnswer>,
}

impl AnswerCache {
    pub fn new(ttl_secs: u64) -> Self {
        let inner = Cache::builder()
            .time_to_live(Duration::from_secs(ttl_secs))
            .max_capacity(512)
            .build();
        Self { inner }
    }

    pub fn get(&self, hash: u64) -> Option<CachedAnswer> {
        self.inner.get(&hash)
    }

    pub fn put(&self, hash: u64, answer: CachedAnswer) {
        self.inner.insert(hash, answer);
    }
}