use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/support_dialog_view.rs"));

/// Renders this component.
pub fn render(
    dark: bool,
    narrow: bool,
    author: impl IntoElement,
    coffee: impl IntoElement,
    paypal: impl IntoElement,
    revolut: impl IntoElement,
) -> gpui::AnyElement {
    let reasons = [
        "Provider integrations (maintenance, testing, API changes)",
        "Builds, signing, and releases for five platforms",
        "Continued product development (desktop app, CLI, MCP server)",
    ];
    let reasons = rangular::host::Value::List(reasons.into_iter().map(Into::into).collect());
    support_dialog_view(
        &super::host([
            ("reasons", reasons),
            ("dark", dark.into()),
            ("narrow", narrow.into()),
        ]),
        super::slot(author),
        super::slot(coffee),
        super::slot(paypal),
        super::slot(revolut),
    )
    .into_any_element()
}
