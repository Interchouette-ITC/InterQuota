use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/account_row_view.rs"));

/// Renders this component.
pub fn render(
    stacked: bool,
    avatar: impl IntoElement,
    details: impl IntoElement,
    actions: impl IntoElement,
) -> gpui::AnyElement {
    account_row_view(
        &super::host([("stacked", stacked.into())]),
        super::slot(avatar),
        super::slot(details),
        super::slot(actions),
    )
    .into_any_element()
}
