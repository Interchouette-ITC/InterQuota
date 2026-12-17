use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/quota_bar_view.rs"));

/// A thin quota bar. `fill` is the shown percentage and its color, `None`
/// for an empty track; `from_right` grows the fill from the right.
pub fn render(dark: bool, fill: Option<(u8, &str)>, from_right: bool) -> gpui::AnyElement {
    let (percent, color) = fill.unwrap_or_default();
    quota_bar_view(&super::host([
        ("dark", dark.into()),
        ("reported", fill.is_some().into()),
        ("percent", percent.to_string().into()),
        ("color", color.into()),
        ("fromRight", from_right.into()),
    ]))
    .into_any_element()
}
