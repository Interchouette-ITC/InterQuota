use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/navigation_view.rs"));

/// Renders this component.
pub fn render(dark: bool, label: &'static str, active: bool) -> gpui::AnyElement {
    navigation_view(&super::host([
        ("dark", dark.into()),
        ("label", label.into()),
        ("active", active.into()),
    ]))
    .into_any_element()
}
