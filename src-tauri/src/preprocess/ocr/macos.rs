//! macOS OCR via Vision (`VNRecognizeTextRequest`, fast level, no language correction so code
//! survives intact).

use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2::AllocAnyThread;
use objc2_core_foundation::CFData;
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
};
use objc2_foundation::{NSArray, NSDictionary, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

use super::OcrError;
use crate::capture::RawFrame;
use crate::preprocess::OcrText;

/// Upper bound on returned text, to keep prompts small.
const MAX_CHARS: usize = 8000;

pub fn recognize(frame: &RawFrame) -> Result<OcrText, OcrError> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    if w == 0 || h == 0 || frame.rgba.len() < w * h * 4 {
        return Err(OcrError::Failed("bad frame".into()));
    }
    autoreleasepool(|_| {
        let data = CFData::from_bytes(&frame.rgba[..w * h * 4]);
        let provider = CGDataProvider::with_cf_data(Some(&data))
            .ok_or_else(|| OcrError::Failed("CGDataProvider".into()))?;
        let space = CGColorSpace::new_device_rgb()
            .ok_or_else(|| OcrError::Failed("CGColorSpace".into()))?;
        // SAFETY: the provider holds w*h*4 bytes of RGBX, matching the geometry passed here.
        let image = unsafe {
            CGImage::new(
                w,
                h,
                8,
                32,
                w * 4,
                Some(&space),
                CGBitmapInfo(CGImageAlphaInfo::NoneSkipLast.0),
                Some(&provider),
                std::ptr::null(),
                false,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        }
        .ok_or_else(|| OcrError::Failed("CGImageCreate".into()))?;

        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Fast);
        request.setUsesLanguageCorrection(false);

        let options: objc2::rc::Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
        // SAFETY: empty options dictionary of the declared key/value types.
        let handler = unsafe {
            VNImageRequestHandler::initWithCGImage_options(
                VNImageRequestHandler::alloc(),
                &image,
                &options,
            )
        };
        let as_request: &VNRequest = &request;
        let requests = NSArray::from_slice(&[as_request]);
        handler
            .performRequests_error(&requests)
            .map_err(|e| OcrError::Failed(e.localizedDescription().to_string()))?;

        let mut out = String::new();
        if let Some(results) = request.results() {
            for obs in results.iter() {
                if let Some(best) = obs.topCandidates(1).firstObject() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&best.string().to_string());
                    if out.len() >= MAX_CHARS {
                        break;
                    }
                }
            }
        }
        if out.len() > MAX_CHARS {
            let cut = (0..=MAX_CHARS)
                .rev()
                .find(|i| out.is_char_boundary(*i))
                .unwrap_or(0);
            out.truncate(cut);
        }
        Ok(OcrText(out))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_frame_returns_empty_text_not_error() {
        let frame = RawFrame::new(vec![255u8; 4 * 200 * 100], 200, 100);
        let r = recognize(&frame).expect("vision runs");
        assert!(r.0.trim().is_empty());
    }
}
