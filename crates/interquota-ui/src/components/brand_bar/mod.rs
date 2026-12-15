use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/brand_bar_view.rs"));

pub fn render(children: impl IntoElement) -> gpui::AnyElement {
    brand_bar_view(&super::host([]), super::slot(children)).into_any_element()
}
