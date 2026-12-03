//! macOS capture via xcap (ScreenCaptureKit-backed on supported versions).

use super::{CaptureError, CaptureTarget, Capturer, PermissionState, RawFrame, Rect};
use async_trait::async_trait;
use std::time::Instant;
use tracing::warn;
use xcap::Monitor;

pub struct MacCapturer;

impl MacCapturer {
    pub fn new() -> Self {
        Self
    }

    fn capture_display(index: u32) -> Result<RawFrame, CaptureError> {
        let monitors = Monitor::all().map_err(|e| CaptureError::Failed(e.to_string()))?;
        let monitor = monitors
            .get(index as usize)
            .or_else(|| monitors.first())
            .ok_or_else(|| CaptureError::Failed("no display".into()))?;
        let image = monitor
            .capture_image()
            .map_err(|e| CaptureError::Failed(e.to_string()))?;
        let width = image.width();
        let height = image.height();
        let rgba = image.into_raw();
        Ok(RawFrame {
            rgba,
            width,
            height,
            captured_at: Instant::now(),
        })
    }

    fn crop_frame(mut frame: RawFrame, rect: &Rect) -> RawFrame {
        let x0 = rect.x.max(0) as u32;
        let y0 = rect.y.max(0) as u32;
        let w = rect.width.min(frame.width.saturating_sub(x0));
        let h = rect.height.min(frame.height.saturating_sub(y0));
        let mut out = vec![0u8; (w * h * 4) as usize];
        for row in 0..h {
            let src_start = ((y0 + row) * frame.width + x0) as usize * 4;
            let dst_start = row as usize * w as usize * 4;
            let len = w as usize * 4;
            if src_start + len <= frame.rgba.len() && dst_start + len <= out.len() {
                out[dst_start..dst_start + len].copy_from_slice(&frame.rgba[src_start..src_start + len]);
            }
        }
        frame.rgba = out;
        frame.width = w;
        frame.height = h;
        frame
    }
}

#[async_trait]
impl Capturer for MacCapturer {
    async fn capture(&self, target: CaptureTarget) -> Result<RawFrame, CaptureError> {
        let target = target;
        tokio::task::spawn_blocking(move || match target {
            CaptureTarget::ActiveWindow => MacCapturer::capture_display(0),
            CaptureTarget::Display(idx) => MacCapturer::capture_display(idx),
            CaptureTarget::Region { display, rect } => {
                let frame = MacCapturer::capture_display(display)?;
                Ok(MacCapturer::crop_frame(frame, &rect))
            }
        })
        .await
        .map_err(|e| CaptureError::Failed(e.to_string()))?
    }

    fn check_permission(&self) -> PermissionState {
        match Monitor::all() {
            Ok(_) => PermissionState::Granted,
            Err(e) => {
                warn!(?e, "screen capture permission check");
                PermissionState::Denied
            }
        }
    }
}