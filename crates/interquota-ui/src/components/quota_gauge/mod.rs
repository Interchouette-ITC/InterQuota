use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/quota_gauge_view.rs"));

/// A vertical gauge with the provider's name on hover.
pub fn render(
    provider_id: &str,
    provider_name: &str,
    dark: bool,
    percent: u8,
    color: &str,
    icon: impl IntoElement,
) -> gpui::AnyElement {
    quota_gauge_view(
        &super::host([
            ("providerId", provider_id.into()),
            ("providerName", provider_name.into()),
            ("dark", dark.into()),
            ("label", format!("{percent}%").into()),
            ("percent", percent.to_string().into()),
            ("color", color.into()),
        ]),
        super::slot(icon),
    )
    .into_any_element()
}
