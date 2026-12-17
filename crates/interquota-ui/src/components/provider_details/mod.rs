use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/provider_details_view.rs"
));

/// A provider row's `icon`, `name` and `description`, with its account
/// `identities` before the text when `leading`, after it otherwise. The
/// text takes `width` pixels, or the free space when `None`.
pub fn render(
    dark: bool,
    icon: impl IntoElement,
    identities: Option<impl IntoElement>,
    leading: bool,
    width: Option<f32>,
    name: impl IntoElement,
    description: impl IntoElement,
) -> gpui::AnyElement {
    provider_details_view(
        &super::host([
            ("dark", dark.into()),
            ("leading", leading.into()),
            ("fill", width.is_none().into()),
            ("width", width.unwrap_or_default().to_string().into()),
        ]),
        super::slot(icon),
        super::slot(super::optional(identities)),
        super::slot(name),
        super::slot(description),
    )
    .into_any_element()
}
