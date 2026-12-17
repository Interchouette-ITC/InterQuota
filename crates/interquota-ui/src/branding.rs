use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, ImageError, imageops::FilterType};

const WORDMARK: &[u8] = include_bytes!("../assets/brand/InterQuota.png");

/// Returns the `InterQuota` wordmark image bytes.
pub fn wordmark(width: u32, height: u32) -> Result<Arc<RenderImage>, ImageError> {
    resized(WORDMARK, width, height)
}

/// Pre-filters a bitmap at the window's physical pixel size before uploading it to GPUI,
/// which otherwise samples large images down poorly.
pub fn resized(bytes: &[u8], width: u32, height: u32) -> Result<Arc<RenderImage>, ImageError> {
    let mut pixels = image::load_from_memory(bytes)?
        .resize_exact(width, height, FilterType::Lanczos3)
        .into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2); // GPUI takes BGRA frames.
    }
    Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

mod icons;
pub use icons::icons;
