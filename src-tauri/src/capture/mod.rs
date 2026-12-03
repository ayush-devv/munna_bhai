mod macos;
mod windows;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub enum CaptureTarget {
    ActiveWindow,
    Display(u32),
    Region {
        display: u32,
        rect: Rect,
    },
}

#[derive(Debug, Clone)]
pub struct RawFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub captured_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionState {
    Granted,
    Denied,
    Unknown,
}

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("permission denied")]
    PermissionDenied,
    #[error("capture failed: {0}")]
    Failed(String),
}

#[async_trait]
pub trait Capturer: Send + Sync {
    async fn capture(&self, target: CaptureTarget) -> Result<RawFrame, CaptureError>;
    fn check_permission(&self) -> PermissionState;
    fn exclude_own_windows(&self) -> bool {
        true
    }
}

pub fn capturer() -> Arc<dyn Capturer> {
    #[cfg(target_os = "macos")]
    {
        return Arc::new(macos::MacCapturer::new());
    }
    #[cfg(target_os = "windows")]
    {
        return Arc::new(windows::WinCapturer::new());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        struct Stub;
        #[async_trait]
        impl Capturer for Stub {
            async fn capture(&self, _target: CaptureTarget) -> Result<RawFrame, CaptureError> {
                Err(CaptureError::Failed("unsupported platform".into()))
            }
            fn check_permission(&self) -> PermissionState {
                PermissionState::Unknown
            }
        }
        Arc::new(Stub)
    }
}

#[cfg(test)]
pub mod mock {
    use super::*;
    pub struct MockCapturer {
        pub frame: Option<RawFrame>,
    }
    #[async_trait]
    impl Capturer for MockCapturer {
        async fn capture(&self, _target: CaptureTarget) -> Result<RawFrame, CaptureError> {
            self.frame
                .clone()
                .ok_or_else(|| CaptureError::Failed("no frame".into()))
        }
        fn check_permission(&self) -> PermissionState {
            PermissionState::Granted
        }
    }
}