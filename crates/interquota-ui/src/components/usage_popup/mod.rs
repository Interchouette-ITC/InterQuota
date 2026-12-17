use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_popup_view.rs"));

/// The popup's scrolled content: the `overview` then each account card.
pub fn render(
    failed: bool,
    empty: bool,
    overview: impl IntoElement,
    cards: impl IntoIterator<Item = impl IntoElement>,
) -> gpui::AnyElement {
    let (cards, card) = super::each(cards);
    usage_popup_view(
        &super::host([
            ("failed", failed.into()),
            ("empty", empty.into()),
            ("cards", cards),
        ]),
        super::slot(overview),
        card,
    )
    .into_any_element()
}
