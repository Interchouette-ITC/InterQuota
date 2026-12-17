use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/brand_bar_view.rs"));

/// Renders this component.
pub fn render(dark: bool, children: impl IntoElement) -> gpui::AnyElement {
    brand_bar_view(&super::host([("dark", dark.into())]), super::slot(children)).into_any_element()
}
