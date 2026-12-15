use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/navigation_view.rs"));

pub fn render() -> gpui::AnyElement {
    navigation_view(&super::host([])).into_any_element()
}
