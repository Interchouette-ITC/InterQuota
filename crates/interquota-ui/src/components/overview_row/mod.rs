use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/overview_row_view.rs"));

/// A provider in the overview list: `icon`, `name`, the shown `percent` and
/// its `bar`.
pub fn render(
    icon: impl IntoElement,
    name: impl IntoElement,
    percent: &str,
    color: &str,
    bar: impl IntoElement,
) -> gpui::AnyElement {
    overview_row_view(
        &super::host([("percent", percent.into()), ("color", color.into())]),
        super::slot(icon),
        super::slot(name),
        super::slot(bar),
    )
    .into_any_element()
}
