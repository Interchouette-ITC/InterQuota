use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/provider_details_view.rs"
));

pub fn render(name: impl IntoElement, description: impl IntoElement) -> gpui::AnyElement {
    provider_details_view(
        &super::host([]),
        super::slot(name),
        super::slot(description),
    )
    .into_any_element()
}
