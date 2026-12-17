use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/provider_row_view.rs"));

pub fn render(
    dark: bool,
    details: impl IntoElement,
    actions: impl IntoElement,
) -> gpui::AnyElement {
    provider_row_view(
        &super::host([("dark", dark.into())]),
        super::slot(details),
        super::slot(actions),
    )
    .into_any_element()
}
