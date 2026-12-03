pub mod hash;
pub mod image;
pub mod ocr;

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
        // and its result is dropped.
        let r = tokio::time::timeout(
            ocr_timeout,
            tokio::task::spawn_blocking(move || ocr::recognize(&ocr_frame)),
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
