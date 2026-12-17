use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/dialog_title_view.rs"));

/// Renders this component.
pub fn render(icon: impl IntoElement, title: &str) -> gpui::AnyElement {
    dialog_title_view(&super::host([("title", title.into())]), super::slot(icon)).into_any_element()
}
