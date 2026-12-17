use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/brand_icon_view.rs"));

/// A provider logo `glyph` in its square tile of `size` pixels.
pub fn render(dark: bool, size: f32, glyph: impl IntoElement) -> gpui::AnyElement {
    brand_icon_view(
        &super::host([("dark", dark.into()), ("size", size.to_string().into())]),
        super::slot(glyph),
    )
    .into_any_element()
}
