#[cfg(any(target_os = "macos", target_os = "windows"))]
mod xcap_impl;
#[cfg(target_os = "macos")]
pub use xcap_impl::request_permission;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use thiserror::Error;

/// Rectangle in the selector window's CSS pixels.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct CssRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Identifies a monitor in both coordinate spaces, because platforms disagree:
/// macOS (CoreGraphics) uses points, Windows uses physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayRef {
    pub logical_center: (f64, f64),
    pub physical_center: (i32, i32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum CaptureTarget {
    /// Front-most window of another app; falls back to `fallback` display.
    ActiveWindow { fallback: Option<DisplayRef> },
    /// A whole display (`None` = primary).
    Display(Option<DisplayRef>),
    /// A region drawn in a selector window covering `display`.
    /// `viewport` is the selector's CSS size; the crop is scaled from it to the captured pixels,
    /// so the result is correct regardless of DPI.
    Region {
        display: DisplayRef,
        rect: CssRect,
        viewport: (f64, f64),
    },
}

impl CaptureTarget {
    pub fn label(&self) -> &'static str {
        match self {
            CaptureTarget::ActiveWindow { .. } => "window",
            CaptureTarget::Display(_) => "display",
            CaptureTarget::Region { .. } => "region",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RawFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Set when capture fell back to a different target.
    pub note: Option<String>,
}

impl RawFrame {
    pub fn new(rgba: Vec<u8>, width: u32, height: u32) -> Self {
        Self {
            rgba,
            width,
            height,
            note: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PermissionState {
    Granted,
    Denied,
    Unknown,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CaptureError {
    #[error("screen recording permission denied")]
    PermissionDenied,
    #[error("selected region is empty")]
    EmptyRegion,
    #[error("capture failed: {0}")]
    Failed(String),
}

#[async_trait]
pub trait Capturer: Send + Sync {
    async fn capture(&self, target: CaptureTarget) -> Result<RawFrame, CaptureError>;
    fn check_permission(&self) -> PermissionState;
}

pub fn capturer() -> Arc<dyn Capturer> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        Arc::new(xcap_impl::XcapCapturer::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        struct Unsupported;
        #[async_trait]
        impl Capturer for Unsupported {
            async fn capture(&self, _t: CaptureTarget) -> Result<RawFrame, CaptureError> {
                Err(CaptureError::Failed("unsupported platform".into()))
            }
            fn check_permission(&self) -> PermissionState {
                PermissionState::Unknown
            }
        }
        Arc::new(Unsupported)
    }
}

/// Converts a CSS-pixel rect drawn over a `viewport`-sized window into a pixel rect of a
/// `frame_w × frame_h` capture of the same display. Returns (x, y, w, h), clamped to the frame.
pub fn css_to_pixels(
    rect: CssRect,
    viewport: (f64, f64),
    frame_w: u32,
    frame_h: u32,
) -> Result<(u32, u32, u32, u32), CaptureError> {
    let (vw, vh) = viewport;
    // Written so NaN fails the check too.
    if !(vw > 0.0 && vh > 0.0 && rect.width > 0.0 && rect.height > 0.0) {
        return Err(CaptureError::EmptyRegion);
    }
    let sx = frame_w as f64 / vw;
    let sy = frame_h as f64 / vh;
    let x0 = (rect.x * sx).floor().clamp(0.0, frame_w as f64);
    let y0 = (rect.y * sy).floor().clamp(0.0, frame_h as f64);
    let x1 = ((rect.x + rect.width) * sx)
        .ceil()
        .clamp(0.0, frame_w as f64);
    let y1 = ((rect.y + rect.height) * sy)
        .ceil()
        .clamp(0.0, frame_h as f64);
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    if w < 2 || h < 2 {
        return Err(CaptureError::EmptyRegion);
    }
    Ok((x0 as u32, y0 as u32, w, h))
}

/// Copies a sub-rectangle out of an RGBA buffer. Caller guarantees the rect is in bounds
/// (as produced by `css_to_pixels`); out-of-bounds input returns `EmptyRegion`.
pub fn crop_rgba(
    rgba: &[u8],
    frame_w: u32,
    frame_h: u32,
    (x, y, w, h): (u32, u32, u32, u32),
) -> Result<RawFrame, CaptureError> {
    let in_bounds = x.checked_add(w).is_some_and(|r| r <= frame_w)
        && y.checked_add(h).is_some_and(|b| b <= frame_h)
        && rgba.len() >= frame_w as usize * frame_h as usize * 4;
    if !in_bounds || w == 0 || h == 0 {
        return Err(CaptureError::EmptyRegion);
    }
    let stride = frame_w as usize * 4;
    let row_len = w as usize * 4;
    let mut out = Vec::with_capacity(row_len * h as usize);
    for row in y as usize..(y + h) as usize {
        let start = row * stride + x as usize * 4;
        out.extend_from_slice(&rgba[start..start + row_len]);
    }
    Ok(RawFrame::new(out, w, h))
}

#[cfg(test)]
pub mod mock {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    pub struct MockCapturer {
        pub result: Mutex<Result<RawFrame, CaptureError>>,
        pub permission: PermissionState,
        pub delay: Duration,
        pub calls: Mutex<Vec<CaptureTarget>>,
    }

    impl MockCapturer {
        pub fn ok(frame: RawFrame) -> Self {
            Self {
                result: Mutex::new(Ok(frame)),
                permission: PermissionState::Granted,
                delay: Duration::ZERO,
                calls: Mutex::new(Vec::new()),
            }
        }
        pub fn set_frame(&self, frame: RawFrame) {
            *self.result.lock().unwrap() = Ok(frame);
        }
        pub fn call_count(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
    }

    #[async_trait]
    impl Capturer for MockCapturer {
        async fn capture(&self, target: CaptureTarget) -> Result<RawFrame, CaptureError> {
            self.calls.lock().unwrap().push(target);
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            self.result.lock().unwrap().clone()
        }
        fn check_permission(&self) -> PermissionState {
            self.permission
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retina_region_scales_to_physical_pixels() {
        // 1440x900 CSS viewport captured as 2880x1800 pixels (2x).
        let r = CssRect {
            x: 100.0,
            y: 50.0,
            width: 200.0,
            height: 100.0,
        };
        assert_eq!(
            css_to_pixels(r, (1440.0, 900.0), 2880, 1800).unwrap(),
            (200, 100, 400, 200)
        );
    }

    #[test]
    fn region_is_clamped_and_empty_rejected() {
        let r = CssRect {
            x: 1400.0,
            y: 880.0,
            width: 500.0,
            height: 500.0,
        };
        assert_eq!(
            css_to_pixels(r, (1440.0, 900.0), 1440, 900).unwrap(),
            (1400, 880, 40, 20)
        );
        let tiny = CssRect {
            x: 5.0,
            y: 5.0,
            width: 0.0,
            height: 3.0,
        };
        assert_eq!(
            css_to_pixels(tiny, (100.0, 100.0), 100, 100),
            Err(CaptureError::EmptyRegion)
        );
        let off = CssRect {
            x: 2000.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        };
        assert_eq!(
            css_to_pixels(off, (100.0, 100.0), 100, 100),
            Err(CaptureError::EmptyRegion)
        );
    }

    #[test]
    fn crop_copies_the_right_pixels() {
        // 4x2 frame; pixel value = index.
        let rgba: Vec<u8> = (0..8u8).flat_map(|i| [i, i, i, 255]).collect();
        let f = crop_rgba(&rgba, 4, 2, (1, 0, 2, 2)).unwrap();
        assert_eq!((f.width, f.height), (2, 2));
        let firsts: Vec<u8> = f.rgba.chunks(4).map(|p| p[0]).collect();
        assert_eq!(firsts, vec![1, 2, 5, 6]);
        assert!(crop_rgba(&rgba, 4, 2, (3, 0, 2, 1)).is_err());
    }
}
