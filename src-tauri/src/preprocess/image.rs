use bytes::Bytes;
use image::codecs::webp::WebPEncoder;
use image::imageops::{self, FilterType};
use image::{ExtendedColorType, ImageBuffer, ImageEncoder, Rgba};

use super::PrepError;
use crate::capture::RawFrame;

/// Resizes so the long edge is at most `max_edge`, then encodes lossless WebP
/// (lossless keeps small text crisp; screenshots compress well this way).
pub fn encode(frame: &RawFrame, max_edge: u32) -> Result<(Bytes, &'static str), PrepError> {
    let (w, h) = (frame.width, frame.height);
    let view: ImageBuffer<Rgba<u8>, &[u8]> = ImageBuffer::from_raw(w, h, frame.rgba.as_slice())
        .ok_or_else(|| PrepError::Encode(format!("buffer too small for {w}x{h}")))?;

    let (nw, nh) = fit(w, h, max_edge);
    let mut out = Vec::new();
    let enc = WebPEncoder::new_lossless(&mut out);
    let res = if (nw, nh) == (w, h) {
        enc.write_image(view.as_raw(), w, h, ExtendedColorType::Rgba8)
    } else {
        let small = imageops::resize(&view, nw, nh, FilterType::Triangle);
        enc.write_image(small.as_raw(), nw, nh, ExtendedColorType::Rgba8)
    };
    res.map_err(|e| PrepError::Encode(e.to_string()))?;
    Ok((Bytes::from(out), "image/webp"))
}

pub fn fit(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= max_edge || max_edge == 0 {
        return (w, h);
    }
    let scale = max_edge as f64 / long as f64;
    (
        ((w as f64 * scale).round() as u32).max(1),
        ((h as f64 * scale).round() as u32).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_aspect() {
        assert_eq!(fit(2880, 1800, 1568), (1568, 980));
        assert_eq!(fit(1000, 3000, 1500), (500, 1500));
        assert_eq!(fit(800, 600, 1568), (800, 600));
    }

    #[test]
    fn encodes_webp() {
        let frame = RawFrame::new(vec![128u8; 4 * 64 * 32], 64, 32);
        let (bytes, mt) = encode(&frame, 1568).unwrap();
        assert_eq!(mt, "image/webp");
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WEBP");
    }

    #[test]
    fn rejects_short_buffer() {
        let frame = RawFrame::new(vec![0u8; 10], 64, 32);
        assert!(encode(&frame, 1568).is_err());
    }
}
