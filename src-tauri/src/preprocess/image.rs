use bytes::Bytes;
use image::{imageops::FilterType, DynamicImage, ImageBuffer, RgbaImage};
use std::io::Cursor;
use thiserror::Error;

use crate::capture::RawFrame;
use crate::config::PreprocessConfig;

#[derive(Debug, Error)]
pub enum ImageError {
    #[error("image: {0}")]
    Img(#[from] image::ImageError),
}

pub async fn encode_webp(frame: &RawFrame, cfg: &PreprocessConfig) -> Result<Bytes, ImageError> {
    let frame = frame.clone();
    let cfg = cfg.clone();
    tokio::task::spawn_blocking(move || encode_webp_blocking(&frame, &cfg))
        .await
        .map_err(|e| ImageError::Img(image::ImageError::IoError(std::io::Error::other(e.to_string())))?)?
}

fn encode_webp_blocking(frame: &RawFrame, cfg: &PreprocessConfig) -> Result<Bytes, ImageError> {
    let img: RgbaImage =
        ImageBuffer::from_raw(frame.width, frame.height, frame.rgba.clone())
            .ok_or_else(|| image::ImageError::Parameter(format!("bad dims {}x{}", frame.width, frame.height)))?;
    let mut dyn_img = DynamicImage::ImageRgba8(img);
    let max = cfg.max_edge_px;
    let (w, h) = (dyn_img.width(), dyn_img.height());
    if w > max || h > max {
        let nw = if w >= h { max } else { (w as f64 * max as f64 / h as f64) as u32 };
        let nh = if w >= h { (h as f64 * max as f64 / w as f64) as u32 } else { max };
        dyn_img = dyn_img.resize(nw.max(1), nh.max(1), FilterType::Triangle);
    }
    let mut buf = Vec::new();
    let mut cursor = Cursor::new(&mut buf);
    dyn_img.write_to(&mut cursor, image::ImageFormat::WebP)?;
    Ok(Bytes::from(buf))
}