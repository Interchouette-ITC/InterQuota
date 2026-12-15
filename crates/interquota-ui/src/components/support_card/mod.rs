use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/support_card_view.rs"));

pub fn render(dark: bool, label: &str, icon: impl IntoElement) -> gpui::AnyElement {
    support_card_view(
        &super::host([("dark", dark.into()), ("label", label.into())]),
        super::slot(icon),
    )
    .into_any_element()
}
