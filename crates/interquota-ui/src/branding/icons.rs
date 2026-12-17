use image::{
    ImageError, Rgba, RgbaImage,
    imageops::{FilterType, overlay, resize},
};

const Q_ICON: &[u8] = include_bytes!("../../assets/brand/Q.png");

/// The Q on a rounded tile, shared by the tray and the window title bar.
pub fn icons<const N: usize>(sizes: [u32; N]) -> Result<[RgbaImage; N], ImageError> {
    let source = image::load_from_memory(Q_ICON)?.into_rgba8();

    Ok(sizes.map(|size| {
        // Compose at 4x so the background and outline also have smooth edges.
        let canvas_size = size * 4;
        let inset = canvas_size / 7;
        let mark_size = canvas_size - 2 * inset;
        let mark = resize(&source, mark_size, mark_size, FilterType::Lanczos3);
        let mut canvas = white_tile(canvas_size);
        overlay(&mut canvas, &mark, i64::from(inset), i64::from(inset));
        resize(&canvas, size, size, FilterType::Lanczos3)
    }))
}

fn white_tile(size: u32) -> RgbaImage {
    let radius = size / 4;
    RgbaImage::from_fn(size, size, |x, y| {
        let dx = x.abs_diff(x.clamp(radius, size - radius - 1));
        let dy = y.abs_diff(y.clamp(radius, size - radius - 1));
        if dx * dx + dy * dy <= radius * radius {
            Rgba([255, 247, 251, 255])
        } else {
            Rgba([0; 4])
        }
    })
}
