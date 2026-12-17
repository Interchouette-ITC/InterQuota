use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_identity_view.rs"));

/// The provider and saved `status`, followed by the plan and account label when available.
pub fn render(
    dark: bool,
    provider: &str,
    status: impl IntoElement,
    plan: Option<impl IntoElement>,
    label: Option<impl IntoElement>,
) -> gpui::AnyElement {
    usage_identity_view(
        &super::host([
            ("dark", dark.into()),
            ("provider", provider.into()),
            ("hasPlan", plan.is_some().into()),
            ("hasLabel", label.is_some().into()),
        ]),
        super::slot(status),
        super::slot(super::optional(plan)),
        super::slot(super::optional(label)),
    )
    .into_any_element()
}
