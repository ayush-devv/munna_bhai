use super::OcrError;
use crate::capture::RawFrame;
use crate::preprocess::OcrText;

/// ponytail: Vision OCR deferred; return empty until native bindings added.
pub async fn recognize(_frame: &RawFrame) -> Result<OcrText, OcrError> {
    Err(OcrError::Failed("ocr stub".into()))
}