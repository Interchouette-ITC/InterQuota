use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/menu_bar_view.rs"));

/// The application menu strip above the header.
pub fn render(dark: bool, menu: impl IntoElement) -> gpui::AnyElement {
    menu_bar_view(&super::host([("dark", dark.into())]), super::slot(menu)).into_any_element()
}
