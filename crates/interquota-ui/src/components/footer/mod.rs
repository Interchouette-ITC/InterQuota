use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/footer_view.rs"));

pub fn render(
    support: impl IntoElement,
    version: impl IntoElement,
    about: impl IntoElement,
    usage: impl IntoElement,
) -> gpui::AnyElement {
    footer_view(
        &super::host([
            ("product", "InterQuota · ".into()),
            ("separator", " · ".into()),
        ]),
        super::slot(support),
        super::slot(version),
        super::slot(about),
        super::slot(usage),
    )
    .into_any_element()
}
