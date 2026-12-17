use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/connect_dialog_view.rs"));

/// Renders this component.
pub fn render(
    dark: bool,
    browser: bool,
    manual: bool,
    code: impl IntoElement,
    input: impl IntoElement,
    actions: impl IntoElement,
) -> gpui::AnyElement {
    connect_dialog_view(
        &super::host([
            ("dark", dark.into()),
            ("browser", browser.into()),
            ("manual", manual.into()),
        ]),
        super::slot(code),
        super::slot(input),
        super::slot(actions),
    )
    .into_any_element()
}
