use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/account_summary_view.rs"
));

/// Renders this component.
pub fn render(dark: bool, more: String) -> gpui::AnyElement {
    account_summary_view(&super::host([("dark", dark.into()), ("more", more.into())]))
        .into_any_element()
}
