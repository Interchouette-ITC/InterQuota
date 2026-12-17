use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/clock_bar_view.rs"));

/// Renders this component.
pub fn render(clock: &str, toggle: impl IntoElement) -> gpui::AnyElement {
    clock_bar_view(&super::host([("clock", clock.into())]), super::slot(toggle)).into_any_element()
}
