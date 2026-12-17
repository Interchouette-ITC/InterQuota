use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/about_dialog_view.rs"));

/// Renders this component.
pub fn render(
    dark: bool,
    version: &str,
    description: impl IntoElement,
    stack: impl IntoElement,
    acknowledgments: impl IntoElement,
    links: impl IntoElement,
) -> gpui::AnyElement {
    about_dialog_view(
        &super::host([]),
        super::slot(description),
        super::slot(super::build_info::render(dark, version)),
        super::slot(stack),
        super::slot(acknowledgments),
        super::slot(links),
    )
    .into_any_element()
}
