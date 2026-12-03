use super::OcrError;
use crate::capture::RawFrame;
use crate::preprocess::OcrText;

/// Windows.Media.Ocr is not wired yet (needs WinRT async bridging + a Windows CI runner to
/// verify). The router treats "no OCR" as a neutral signal, so this is safe to ship.
pub fn recognize(_frame: &RawFrame) -> Result<OcrText, OcrError> {
    Err(OcrError::Unavailable("Windows OCR not implemented".into()))
}
