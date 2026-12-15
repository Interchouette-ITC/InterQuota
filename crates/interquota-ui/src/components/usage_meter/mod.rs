use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_meter_view.rs"));

pub fn render(
    dark: bool,
    available: String,
    reset: String,
    label: impl IntoElement,
    bar: impl IntoElement,
) -> gpui::AnyElement {
    usage_meter_view(
        &super::host([
            ("dark", dark.into()),
            ("available", available.into()),
            ("reset", reset.into()),
        ]),
        super::slot(label),
        super::slot(bar),
    )
    .into_any_element()
}
