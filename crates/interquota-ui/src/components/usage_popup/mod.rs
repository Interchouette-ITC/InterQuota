use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_popup_view.rs"));

pub fn render(failed: bool, empty: bool, cards: impl IntoElement) -> gpui::AnyElement {
    usage_popup_view(
        &super::host([("failed", failed.into()), ("empty", empty.into())]),
        super::slot(cards),
    )
    .into_any_element()
}
