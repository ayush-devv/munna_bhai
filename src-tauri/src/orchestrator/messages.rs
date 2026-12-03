use crate::capture::{CaptureTarget, RawFrame, Rect};
use crate::llm::TokenEvent;
use crate::preprocess::Prepared;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum OrchMsg {
    Trigger {
        target: CaptureTarget,
        verify: bool,
    },
    FollowUp {
        text: String,
    },
    RegionReady {
        display: u32,
        rect: Rect,
    },
    FrameReady(RawFrame),
    PreparedReady(Prepared),
    Token(TokenEvent),
    Feedback {
        req_id: Uuid,
        value: i32,
    },
    TickWatchdog,
    #[cfg(test)]
    TestInject(TokenEvent),
}