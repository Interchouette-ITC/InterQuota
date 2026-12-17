use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_identity_view.rs"));

/// The provider name, the account `label` when it differs, and the saved
/// `status`.
pub fn render(
    dark: bool,
    provider: &str,
    status: impl IntoElement,
    label: Option<impl IntoElement>,
) -> gpui::AnyElement {
    usage_identity_view(
        &super::host([
            ("dark", dark.into()),
            ("provider", provider.into()),
            ("hasLabel", label.is_some().into()),
        ]),
        super::slot(super::optional(label)),
        super::slot(status),
    )
    .into_any_element()
}
