use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_identity_view.rs"));

pub fn render(
    dark: bool,
    provider: &str,
    status: String,
    label: impl IntoElement,
) -> gpui::AnyElement {
    usage_identity_view(
        &super::host([
            ("dark", dark.into()),
            ("provider", provider.into()),
            ("status", status.into()),
        ]),
        super::slot(label),
    )
    .into_any_element()
}
