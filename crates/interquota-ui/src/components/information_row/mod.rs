use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/information_row_view.rs"
));

/// Renders this component.
pub fn render(dark: bool, key: &str, value: &str) -> gpui::AnyElement {
    information_row_view(&super::host([
        ("dark", dark.into()),
        ("key", key.into()),
        ("value", value.into()),
    ]))
    .into_any_element()
}
