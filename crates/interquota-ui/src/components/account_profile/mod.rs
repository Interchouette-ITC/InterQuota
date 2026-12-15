use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/account_profile_view.rs"
));

pub fn render(avatar: impl IntoElement, label: impl IntoElement) -> gpui::AnyElement {
    account_profile_view(&super::host([]), super::slot(avatar), super::slot(label))
        .into_any_element()
}
