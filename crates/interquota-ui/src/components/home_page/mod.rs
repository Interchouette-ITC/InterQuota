use gpui::prelude::*;

include!(concat!(env!("OUT_DIR"), "/rangular/home_page_view.rs"));

/// Home page load status.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Loading,
    Failed,
    Empty,
    Ready,
}

/// Home: the header, then the overview `sidebar` beside the `cards`.
pub fn render(
    dark: bool,
    status: Status,
    header: impl IntoElement,
    sidebar: impl IntoElement,
    cards: impl IntoElement,
) -> gpui::AnyElement {
    home_page_view(
        &super::host([
            ("dark", dark.into()),
            ("loading", (status == Status::Loading).into()),
            ("failed", (status == Status::Failed).into()),
            ("empty", (status == Status::Empty).into()),
        ]),
        super::slot(header),
        super::slot(sidebar),
        super::slot(cards),
    )
    .into_any_element()
}
