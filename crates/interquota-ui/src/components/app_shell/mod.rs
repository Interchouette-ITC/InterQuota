use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/app_shell_view.rs"));

/// Renders this component.
pub fn render(
    header: impl IntoElement,
    page: impl IntoElement,
    footer: impl IntoElement,
) -> gpui::AnyElement {
    app_shell_view(
        &super::host([]),
        super::slot(header),
        super::slot(page),
        super::slot(footer),
    )
    .into_any_element()
}
