use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/popup_footer_view.rs"));

pub fn render(quit: impl IntoElement, close: impl IntoElement) -> gpui::AnyElement {
    popup_footer_view(&super::host([]), super::slot(quit), super::slot(close)).into_any_element()
}
