use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/owl_frame_view.rs"));

/// Keeps the owl's room, `width` by `height` logical pixels, while its
/// `image` is missing.
pub fn render(width: f32, height: f32, image: Option<impl IntoElement>) -> gpui::AnyElement {
    owl_frame_view(
        &super::host([
            ("width", width.to_string().into()),
            ("height", height.to_string().into()),
        ]),
        super::slot(super::optional(image)),
    )
    .into_any_element()
}
