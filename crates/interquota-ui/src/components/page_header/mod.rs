use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/page_header_view.rs"));

/// The title and subtitle every page opens with; `actions` sit on the right.
pub fn render(
    dark: bool,
    title: &str,
    subtitle: &str,
    actions: impl IntoIterator<Item = impl IntoElement>,
) -> gpui::AnyElement {
    let (actions, action) = super::each(actions);
    page_header_view(
        &super::host([
            ("dark", dark.into()),
            ("title", title.into()),
            ("subtitle", subtitle.into()),
            ("actions", actions),
        ]),
        action,
    )
    .into_any_element()
}
