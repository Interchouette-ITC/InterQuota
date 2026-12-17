use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/header_view.rs"));

/// Renders this component.
pub fn render(
    clock: impl IntoElement,
    brand: impl IntoElement,
    navigation: impl IntoElement,
) -> gpui::AnyElement {
    header_view(
        &super::host([]),
        super::slot(clock),
        super::slot(brand),
        super::slot(navigation),
    )
    .into_any_element()
}
