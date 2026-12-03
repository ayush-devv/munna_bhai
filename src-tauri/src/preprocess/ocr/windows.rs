use super::OcrError;
use crate::capture::RawFrame;
use crate::preprocess::OcrText;

/// ponytail: Windows.Media.Ocr deferred; return empty until COM wiring added.
pub async fn recognize(_frame: &RawFrame) -> Result<OcrText, OcrError> {
    Err(OcrError::Failed("ocr stub".into()))
}