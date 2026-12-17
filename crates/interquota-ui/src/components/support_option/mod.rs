use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/support_option_view.rs"));

/// A funding `card` with its `copy` link button below.
pub fn render(narrow: bool, card: impl IntoElement, copy: impl IntoElement) -> gpui::AnyElement {
    support_option_view(
        &super::host([("narrow", narrow.into())]),
        super::slot(card),
        super::slot(copy),
    )
    .into_any_element()
}
