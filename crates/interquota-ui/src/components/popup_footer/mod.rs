use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/popup_footer_view.rs"));

/// Renders this component.
pub fn render(
    dark: bool,
    quit: impl IntoElement,
    display: impl IntoElement,
    close: impl IntoElement,
) -> gpui::AnyElement {
    popup_footer_view(
        &super::host([("dark", dark.into())]),
        super::slot(quit),
        super::slot(display),
        super::slot(close),
    )
    .into_any_element()
}
