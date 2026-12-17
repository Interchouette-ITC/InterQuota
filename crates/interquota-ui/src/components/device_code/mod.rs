use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/device_code_view.rs"));

/// Renders this component.
pub fn render(code: impl IntoElement, copy: impl IntoElement) -> gpui::AnyElement {
    device_code_view(&super::host([]), super::slot(code), super::slot(copy)).into_any_element()
}
