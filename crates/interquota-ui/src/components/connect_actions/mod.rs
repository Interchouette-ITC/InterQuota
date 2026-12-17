use gpui::prelude::*;

include!(concat!(
    env!("OUT_DIR"),
    "/rangular/connect_actions_view.rs"
));

/// Renders this component.
pub fn render(
    browser: impl IntoElement,
    copy: impl IntoElement,
    cancel: impl IntoElement,
    submit: impl IntoElement,
) -> gpui::AnyElement {
    connect_actions_view(
        &super::host([]),
        super::slot(browser),
        super::slot(copy),
        super::slot(cancel),
        super::slot(submit),
    )
    .into_any_element()
}
