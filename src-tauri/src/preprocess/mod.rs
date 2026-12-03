pub mod hash;
pub mod image;
pub mod ocr;

use bytes::Bytes;
use crate::capture::RawFrame;
use crate::config::PipelineConfig;

#[derive(Debug, Clone)]
pub struct OcrText(pub String);

#[derive(Debug, Clone)]
pub struct Prepared {
    pub webp: Bytes,
    pub ocr: Option<OcrText>,
    pub hash: u64,
    pub dims: (u32, u32),
}

pub async fn hash_frame(frame: &RawFrame) -> u64 {
    hash::dhash_rgba(&frame.rgba, frame.width, frame.height)
}

pub async fn prepare_miss_path(
    frame: RawFrame,
    cfg: &PipelineConfig,
) -> Prepared {
    let hash = hash::dhash_rgba(&frame.rgba, frame.width, frame.height);
    let ocr_timeout = std::time::Duration::from_millis(cfg.preprocess.ocr_timeout_ms);
    let frame_for_ocr = frame.clone();
    let cfg_preprocess = cfg.preprocess.clone();

    let (webp, ocr) = tokio::join!(
        async move { image::encode_webp(&frame, &cfg_preprocess) },
        async move {
            match tokio::time::timeout(ocr_timeout, ocr::recognize(&frame_for_ocr)).await {
                Ok(Ok(t)) => Some(t),
                _ => None,
            }
        }
    );
    let webp = webp.expect("encode_webp panics only on bad state");
    let dims = (frame.width, frame.height);
    Prepared {
        webp,
        ocr,
        hash,
        dims,
    }
}

pub async fn prepare_fast_hash(frame: &RawFrame, cfg: &PipelineConfig) -> (u64, Prepared) {
    let hash = hash::dhash_rgba(&frame.rgba, frame.width, frame.height);
    let webp = image::encode_webp(frame, &cfg.preprocess)
        .await
        .unwrap_or_else(|_| Bytes::new());
    let prepared = Prepared {
        webp,
        ocr: None,
        hash,
        dims: (frame.width, frame.height),
    };
    (hash, prepared)
}