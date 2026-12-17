use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/about_links_view.rs"));

/// Renders this component.
pub fn render(
    narrow: bool,
    source: impl IntoElement,
    support: impl IntoElement,
    author: impl IntoElement,
) -> gpui::AnyElement {
    about_links_view(
        &super::host([("narrow", narrow.into())]),
        super::slot(source),
        super::slot(support),
        super::slot(author),
    )
    .into_any_element()
}
