use gpui::{AnyElement, IntoElement};
use tracing::Level;

mod page_view {
    use gpui::prelude::*;
    include!(concat!(env!("OUT_DIR"), "/rangular/logs_page_view.rs"));
}
mod row_view {
    use gpui::prelude::*;
    include!(concat!(env!("OUT_DIR"), "/rangular/logs_row_view.rs"));
}
mod chip_view {
    use gpui::prelude::*;
    include!(concat!(env!("OUT_DIR"), "/rangular/logs_chip_view.rs"));
}
mod toolbar_view {
    use gpui::prelude::*;
    include!(concat!(env!("OUT_DIR"), "/rangular/logs_toolbar_view.rs"));
}

/// Renders the diagnostics logs page shell.
pub fn page(
    dark: bool,
    compact: bool,
    summary: &str,
    empty: &str,
    header: AnyElement,
    toolbar: AnyElement,
    stream: impl IntoElement,
) -> AnyElement {
    page_view::logs_page_view(
        &super::host([
            ("dark", dark.into()),
            ("compact", compact.into()),
            ("summary", summary.into()),
            ("empty", empty.into()),
            ("hasRows", empty.is_empty().into()),
        ]),
        super::slot(header),
        super::slot(toolbar),
        super::slot(stream),
    )
    .into_any_element()
}

/// Renders the logs toolbar.
pub fn toolbar(
    chips: impl IntoIterator<Item = impl IntoElement>,
    search: impl IntoElement,
    follow: impl IntoElement,
    actions: impl IntoIterator<Item = impl IntoElement>,
) -> AnyElement {
    let (chips, chip) = super::each(chips);
    let (actions, action) = super::each(actions);
    toolbar_view::logs_toolbar_view(
        &super::host([("chips", chips), ("actions", actions)]),
        chip,
        super::slot(search),
        super::slot(follow),
        action,
    )
    .into_any_element()
}

/// Level chip; `None` is the All chip.
pub fn chip(dark: bool, level: Option<Level>, active: bool) -> AnyElement {
    let on = |wanted: Option<Level>| (active && level == wanted).into();
    chip_view::logs_chip_view(&super::host([
        ("dark", dark.into()),
        ("active", active.into()),
        ("label", level.map_or("ALL", |level| level.as_str()).into()),
        ("all", on(None)),
        ("error", on(Some(Level::ERROR))),
        ("warn", on(Some(Level::WARN))),
        ("info", on(Some(Level::INFO))),
        ("debug", on(Some(Level::DEBUG))),
    ]))
    .into_any_element()
}

/// One log row binding for the template.
pub struct Row<'a> {
    pub level: Level,
    pub time: &'a str,
    pub target: &'a str,
    pub message: &'a str,
    pub details: Option<AnyElement>,
    pub copy: AnyElement,
}

/// One event line; `toggle` runs when the line is clicked.
pub fn row(
    dark: bool,
    compact: bool,
    alternate: bool,
    row: Row<'_>,
    toggle: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let host = super::host([
        ("dark", dark.into()),
        ("compact", compact.into()),
        ("alternate", alternate.into()),
        ("time", row.time.into()),
        ("level", row.level.as_str().into()),
        ("expanded", row.details.is_some().into()),
        ("error", (row.level == Level::ERROR).into()),
        ("warn", (row.level == Level::WARN).into()),
        ("info", (row.level == Level::INFO).into()),
        ("debug", (row.level == Level::DEBUG).into()),
        ("trace", (row.level == Level::TRACE).into()),
    ]);
    rangular::gpui::on_action(&host, move |action, _, window, cx| {
        if action == "toggle" {
            toggle(window, cx);
        }
    });
    row_view::logs_row_view(
        &host,
        super::slot(super::truncated(row.target.to_owned())),
        super::slot(super::truncated(row.message.to_owned())),
        super::slot(row.copy),
        super::slot(super::optional(row.details)),
    )
    .into_any_element()
}
