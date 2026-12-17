use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/account_profile_view.rs"
));

/// Renders this component.
pub fn render(dark: bool, avatar: impl IntoElement, label: &str) -> gpui::AnyElement {
    account_profile_view(
        &super::host([("dark", dark.into())]),
        super::slot(avatar),
        super::slot(super::truncated(label.to_owned())),
    )
    .into_any_element()
}
