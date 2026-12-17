use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/muted_text_view.rs"));

/// Renders this component.
pub fn render(dark: bool, text: impl IntoElement) -> gpui::AnyElement {
    muted_text_view(&super::host([("dark", dark.into())]), super::slot(text)).into_any_element()
}
