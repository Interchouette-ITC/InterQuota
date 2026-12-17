use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/popup_window_view.rs"));

/// The tray popup: the scrolled `list` above the `footer` bar.
pub fn render(dark: bool, list: impl IntoElement, footer: impl IntoElement) -> gpui::AnyElement {
    popup_window_view(
        &super::host([("dark", dark.into())]),
        super::slot(list),
        super::slot(footer),
    )
    .into_any_element()
}
