use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_meter_view.rs"));

/// A quota meter. Above the bar: `label`, and the `reset` date on the
/// right. Below: the time `left`, then the `available` text in its color on
/// the right, or "Not reported" when `None`.
pub fn render(
    dark: bool,
    label: impl IntoElement,
    reset: Option<impl IntoElement>,
    bar: impl IntoElement,
    left: Option<&str>,
    available: Option<(&str, &str)>,
) -> gpui::AnyElement {
    let (text, color) = available.unwrap_or_default();
    usage_meter_view(
        &super::host([
            ("dark", dark.into()),
            ("hasReset", reset.is_some().into()),
            ("left", left.unwrap_or_default().into()),
            ("reported", available.is_some().into()),
            ("available", text.into()),
            ("color", color.into()),
        ]),
        super::slot(label),
        super::slot(super::optional(reset)),
        super::slot(bar),
    )
    .into_any_element()
}
