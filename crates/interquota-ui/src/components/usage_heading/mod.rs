use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_heading_view.rs"));

/// The model group heading above its meters.
pub fn render(title: &str) -> gpui::AnyElement {
    usage_heading_view(&super::host([("title", title.into())])).into_any_element()
}
