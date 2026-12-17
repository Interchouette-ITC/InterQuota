use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/providers_page_view.rs"));

/// Renders this component.
pub fn render(
    dark: bool,
    loading: bool,
    header: impl IntoElement,
    list: impl IntoElement,
) -> gpui::AnyElement {
    providers_page_view(
        &super::host([("dark", dark.into()), ("loading", loading.into())]),
        super::slot(header),
        super::slot(list),
    )
    .into_any_element()
}
