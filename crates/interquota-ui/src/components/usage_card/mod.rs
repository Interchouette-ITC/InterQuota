use gpui::{Div, div, prelude::*};

include!(concat!(env!("OUT_DIR"), "/rangular/usage_card_view.rs"));

/// Renders the leading element of a usage card.
pub fn leading(icon: impl IntoElement, identity: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .items_center()
        .gap_2()
        .child(icon)
        .child(div().flex_1().min_w_0().child(identity))
}

/// An account card: the provider `leading` area, the optional `refresh` and fold
/// `toggle`, then its `items` (headings, meters, notes) in a panel. Home
/// cards are `framed`.
pub fn render(
    dark: bool,
    framed: bool,
    leading: impl IntoElement,
    refresh: Option<impl IntoElement>,
    toggle: Option<impl IntoElement>,
    items: impl IntoIterator<Item = impl IntoElement>,
) -> gpui::AnyElement {
    let (items, item) = super::each(items);
    usage_card_view(
        &super::host([
            ("dark", dark.into()),
            ("framed", framed.into()),
            ("framedDark", (framed && dark).into()),
            ("items", items),
        ]),
        super::slot(leading),
        super::slot(super::optional(refresh)),
        super::slot(super::optional(toggle)),
        item,
    )
    .into_any_element()
}
