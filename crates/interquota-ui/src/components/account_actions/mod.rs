use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/account_actions_view.rs"
));

/// Renders this component.
pub fn render(refresh: impl IntoElement, remove: impl IntoElement) -> gpui::AnyElement {
    account_actions_view(&super::host([]), super::slot(refresh), super::slot(remove))
        .into_any_element()
}
