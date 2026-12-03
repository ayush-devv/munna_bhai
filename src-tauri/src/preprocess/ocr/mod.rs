#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use crate::capture::RawFrame;
use crate::preprocess::OcrText;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum OcrError {
    #[error("ocr failed: {0}")]
    Failed(String),
}

pub async fn recognize(frame: &RawFrame) -> Result<OcrText, OcrError> {
    #[cfg(target_os = "macos")]
    {
        return macos::recognize(frame).await;
    }
    #[cfg(target_os = "windows")]
    {
        return windows::recognize(frame).await;
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = frame;
        Err(OcrError::Failed("no ocr".into()))
    }
}