use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/quota_overview_view.rs"));

/// The overview box: title and `order` switch, `caption`, `body` and the
/// next `reset`.
pub fn render(
    dark: bool,
    caption: &str,
    order: impl IntoElement,
    body: impl IntoElement,
    reset: Option<impl IntoElement>,
) -> gpui::AnyElement {
    quota_overview_view(
        &super::host([
            ("dark", dark.into()),
            ("caption", caption.into()),
            ("hasReset", reset.is_some().into()),
        ]),
        super::slot(order),
        super::slot(body),
        super::slot(super::optional(reset)),
    )
    .into_any_element()
}
