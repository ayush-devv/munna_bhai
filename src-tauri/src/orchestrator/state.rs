use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub enum OrchestratorState {
    Idle,
    Capturing,
    Preprocessing,
    CacheServe,
    Requesting,
    Streaming,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub enum StatusUi {
    Idle,
    Capturing,
    Thinking,
    CacheHit,
}