//! Best-effort OCR hint. Blocking; callers run it on a blocking thread with a timeout.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use thiserror::Error;

use crate::capture::RawFrame;
use crate::preprocess::OcrText;

#[derive(Debug, Error)]
pub enum OcrError {
    #[error("ocr unavailable: {0}")]
    Unavailable(String),
    #[error("ocr failed: {0}")]
    Failed(String),
}

/// Loads the OCR framework once so the first real capture isn't penalised by a cold start
/// (which could otherwise exceed `ocr_timeout_ms`). Blocking; call from a blocking thread.
pub fn warm_up() {
    let _ = recognize(&RawFrame::new(vec![255u8; 4 * 64 * 64], 64, 64));
}

pub fn recognize(frame: &RawFrame) -> Result<OcrText, OcrError> {
    #[cfg(target_os = "macos")]
    {
        macos::recognize(frame)
    }
    #[cfg(target_os = "windows")]
    {
        windows::recognize(frame)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = frame;
        Err(OcrError::Unavailable("no OCR on this platform".into()))
    }
}
