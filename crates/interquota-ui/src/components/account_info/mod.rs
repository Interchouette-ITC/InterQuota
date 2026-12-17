use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/account_info_view.rs"));

/// Renders this component.
pub fn render(
    dark: bool,
    warning: bool,
    label: &str,
    detail: impl IntoElement,
) -> gpui::AnyElement {
    account_info_view(
        &super::host([
            ("dark", dark.into()),
            ("warning", warning.into()),
            ("label", label.into()),
        ]),
        super::slot(detail),
    )
    .into_any_element()
}
