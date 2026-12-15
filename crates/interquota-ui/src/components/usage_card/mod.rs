use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/usage_card_view.rs"));

pub fn render(
    dark: bool,
    empty: bool,
    icon: impl IntoElement,
    identity: impl IntoElement,
    meters: impl IntoElement,
) -> gpui::AnyElement {
    usage_card_view(
        &super::host([("dark", dark.into()), ("empty", empty.into())]),
        super::slot(icon),
        super::slot(identity),
        super::slot(meters),
    )
    .into_any_element()
}
