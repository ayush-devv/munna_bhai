pub mod hash;
pub mod image;
pub mod ocr;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use thiserror::Error;
use tracing::debug;

use crate::capture::RawFrame;
use crate::config::PreprocessConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrText(pub String);

/// A capture ready to send: encoded image, optional OCR hint, cache key.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub image: Bytes,
    pub media_type: &'static str,
    pub ocr: Option<OcrText>,
    /// Exact-content key (xxh3 of full-resolution pixels + dims).
    pub hash: u64,
    /// Dimensions of the captured frame (before resize).
    pub dims: (u32, u32),
}

#[derive(Debug, Error, Clone)]
pub enum PrepError {
    #[error("empty frame")]
    Empty,
    #[error("encode failed: {0}")]
    Encode(String),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PrepTimings {
    pub encode_ms: u64,
    pub ocr_ms: u64,
    pub ocr_timed_out: bool,
}

static OCR_BUSY: AtomicBool = AtomicBool::new(false);

/// Exclusive right to run OCR; released on drop (including on panic).
struct OcrSlot;

impl OcrSlot {
    fn try_take() -> Option<Self> {
        (!OCR_BUSY.swap(true, Ordering::AcqRel)).then_some(OcrSlot)
    }
}

impl Drop for OcrSlot {
    fn drop(&mut self) {
        OCR_BUSY.store(false, Ordering::Release);
    }
}

/// Miss path: encode and OCR concurrently. OCR is best-effort and bounded by `ocr_timeout_ms`.
pub async fn prepare(
    frame: Arc<RawFrame>,
    hash: u64,
    cfg: &PreprocessConfig,
) -> Result<(Prepared, PrepTimings), PrepError> {
    if frame.width == 0 || frame.height == 0 {
        return Err(PrepError::Empty);
    }
    let max_edge = cfg.max_edge_px;
    let ocr_timeout = Duration::from_millis(cfg.ocr_timeout_ms);

    let enc_frame = frame.clone();
    let encode = async move {
        let t = tokio::time::Instant::now();
        let r = tokio::task::spawn_blocking(move || image::encode(&enc_frame, max_edge))
            .await
            .map_err(|e| PrepError::Encode(e.to_string()))
            .and_then(|r| r);
        (r, t.elapsed().as_millis() as u64)
    };
    let ocr_frame = frame.clone();
    let ocr = async move {
        let t = tokio::time::Instant::now();
        // The blocking OCR call can't be interrupted; on timeout it finishes in the background
        // and its result is dropped. Only one may run at a time, so rapid hotkey presses can't
        // pile up abandoned OCR calls; while one is still running, this capture skips OCR.
        let Some(slot) = OcrSlot::try_take() else {
            debug!("ocr busy; skipping hint");
            return (None, 0, false);
        };
        let r = tokio::time::timeout(
            ocr_timeout,
            tokio::task::spawn_blocking(move || {
                let _slot = slot; // released when this call finishes, even if abandoned
                ocr::recognize(&ocr_frame)
            }),
        )
        .await;
        let elapsed = t.elapsed().as_millis() as u64;
        match r {
            Ok(Ok(Ok(text))) if !text.0.trim().is_empty() => (Some(text), elapsed, false),
            Ok(Ok(Err(e))) => {
                debug!(%e, "ocr unavailable");
                (None, elapsed, false)
            }
            Err(_) => (None, elapsed, true),
            _ => (None, elapsed, false),
        }
    };

    let ((img, encode_ms), (ocr, ocr_ms, ocr_timed_out)) = tokio::join!(encode, ocr);
    let (bytes, media_type) = img?;
    Ok((
        Prepared {
            image: bytes,
            media_type,
            ocr,
            hash,
            dims: (frame.width, frame.height),
        },
        PrepTimings {
            encode_ms,
            ocr_ms,
            ocr_timed_out,
        },
    ))
}
