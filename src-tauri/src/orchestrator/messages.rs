use std::sync::Arc;

use uuid::Uuid;

use crate::assist_mode::AssistMode;
use crate::capture::{CaptureError, CaptureTarget, RawFrame};
use crate::llm::{LlmBackend, TokenEvent};
use crate::preprocess::{PrepError, PrepTimings, Prepared};
use crate::store::cache::CachedAnswer;

pub enum OrchMsg {
    // ── external ──
    Trigger {
        target: CaptureTarget,
        verify: bool,
        mode: AssistMode,
    },
    FollowUp {
        text: String,
    },
    Feedback {
        req_id: Uuid,
        value: i32,
    },
    Cancel,
    SetBackend(Option<Arc<dyn LlmBackend>>),

    // ── internal: results of spawned stages, always tagged with the request they belong to ──
    CaptureDone {
        req_id: Uuid,
        result: Result<RawFrame, CaptureError>,
        ms: u64,
    },
    PrepDone {
        req_id: Uuid,
        result: Result<PrepOutcome, PrepError>,
    },
    Stream {
        req_id: Uuid,
        ev: TokenEvent,
    },
}

pub enum PrepOutcome {
    /// Exact screen seen before: serve the cached answer, keep the frame for a lazy follow-up.
    Hit {
        hash: u64,
        answer: CachedAnswer,
        frame: Arc<RawFrame>,
        hash_ms: u64,
    },
    Miss {
        prepared: Prepared,
        timings: PrepTimings,
        hash_ms: u64,
    },
}
