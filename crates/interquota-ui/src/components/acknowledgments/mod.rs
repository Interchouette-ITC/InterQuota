use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/acknowledgments_view.rs"
));

/// Renders this component.
pub fn render(icons: impl IntoElement, libraries: impl IntoElement) -> gpui::AnyElement {
    acknowledgments_view(&super::host([]), super::slot(icons), super::slot(libraries))
        .into_any_element()
}
