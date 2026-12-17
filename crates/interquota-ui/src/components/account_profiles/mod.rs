use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/account_profiles_view.rs"
));

/// A provider's accounts side by side between dividers, then the `more`
/// count; `tight` narrows the gaps.
pub fn render(
    dark: bool,
    tight: bool,
    profiles: impl IntoIterator<Item = impl IntoElement>,
    more: Option<impl IntoElement>,
) -> gpui::AnyElement {
    let (profiles, profile) = super::each(profiles);
    account_profiles_view(
        &super::host([
            ("dark", dark.into()),
            ("tight", tight.into()),
            ("profiles", profiles),
        ]),
        profile,
        super::slot(super::optional(more)),
    )
    .into_any_element()
}
