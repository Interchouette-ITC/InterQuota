use std::{sync::Arc, time::Duration};

use gpui::{
    AnyElement, ClipboardItem, Context, Entity, FollowMode, ListAlignment, ListState, Subscription,
    Window, div, list, prelude::*, px,
};
use gpui_kit::{
    base::text::TextView,
    component::{
        ActiveTheme, Disableable, IconName, Sizable,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        switch::Switch,
    },
};
use jiff::tz::TimeZone;
use tracing::Level;

use crate::{
    components::logs_view,
    datetime,
    diagnostics::{self, Entry},
};

/// Level chips, as in the dpt-ledger desktop; Debug also shows Trace.
const LEVELS: [Level; 4] = [Level::ERROR, Level::WARN, Level::INFO, Level::DEBUG];

/// Diagnostics logs page state.
pub struct LogsPage {
    active: bool,
    revision: u64,
    evicted: u64,
    entries: Vec<Arc<Entry>>,
    shown: Vec<Arc<Entry>>,
    levels: Vec<Level>,
    search: Entity<InputState>,
    query: String,
    stream: ListState,
    expanded: Option<u64>,
    zone: TimeZone,
    _search_updates: Subscription,
}

impl LogsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search logs"));
        let search_updates = cx.observe(&search, |page, input, cx| {
            let query = input.read(cx).value().trim().to_lowercase();
            if query != page.query {
                page.query = query;
                page.refilter();
                cx.notify();
            }
        });
        let stream = ListState::new(0, ListAlignment::Top, px(120.));
        stream.set_follow_mode(FollowMode::Tail);
        cx.spawn(async move |page, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if page
                    .update(cx, |page, cx| {
                        if page.active {
                            page.poll(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        Self {
            active: false,
            revision: 0,
            evicted: 0,
            entries: Vec::new(),
            shown: Vec::new(),
            levels: Vec::new(),
            search,
            query: String::new(),
            stream,
            expanded: None,
            zone: TimeZone::system(),
            _search_updates: search_updates,
        }
    }

    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.active = active;
        if active {
            self.poll(cx);
        }
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let Some((revision, evicted, entries)) = diagnostics::snapshot(self.revision) else {
            return;
        };
        let latest = self.entries.last().map_or(0, |row| row.sequence);
        let oldest = entries.first().map_or(revision, |row| row.sequence);
        let removed = self.shown.partition_point(|row| row.sequence < oldest);
        if removed != 0 {
            self.shown.drain(..removed);
            self.stream.splice(0..removed, 0);
        }
        if self.expanded.is_some_and(|id| id < oldest) {
            self.expanded = None;
        }
        let added = entries.partition_point(|entry| entry.sequence <= latest);
        let prev_count = self.shown.len();
        self.shown.extend(
            entries[added..]
                .iter()
                .filter(|row| row.matches(&self.levels, &self.query))
                .cloned(),
        );
        let count = self.shown.len() - prev_count;
        if count != 0 {
            self.stream.splice(prev_count..prev_count, count);
        }
        self.entries = entries;
        self.revision = revision;
        self.evicted = evicted;
        cx.notify();
    }

    fn refilter(&mut self) {
        self.shown = self
            .entries
            .iter()
            .filter(|row| row.matches(&self.levels, &self.query))
            .cloned()
            .collect();
        self.stream.reset(self.shown.len());
        if self.stream.is_following_tail() {
            self.stream.scroll_to_end();
        }
    }

    fn row(&self, index: usize, compact: bool, cx: &Context<Self>) -> AnyElement {
        let entry = &self.shown[index];
        let id = entry.sequence;
        let expanded = self.expanded == Some(id);
        let time = entry
            .timestamp
            .to_zoned_datetime(self.zone.clone())
            .strftime("%H:%M:%S%.3f")
            .to_string();
        let target = entry.target.rsplit("::").next().unwrap_or(&entry.target);
        let message = entry
            .message
            .lines()
            .next()
            .filter(|line| !line.is_empty())
            .map_or_else(
                || {
                    entry.fields.first().map_or_else(
                        || "Event".to_owned(),
                        |(name, value)| format!("{name}: {value}"),
                    )
                },
                str::to_owned,
            );
        let page = cx.weak_entity();
        div()
            .id(("log-entry", id))
            .font_family(cx.theme().mono_font_family.clone())
            .child(logs_view::row(
                cx.theme().is_dark(),
                compact,
                index % 2 == 1,
                logs_view::Row {
                    level: entry.level,
                    time: &time,
                    target,
                    message: &message,
                    details: expanded.then(|| self.details(entry, cx)),
                    copy: Button::new(("log-copy-event", id))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Copy)
                        .tooltip("Copy event")
                        .on_click({
                            let entry = entry.clone();
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(entry.details()));
                            }
                        })
                        .into_any_element(),
                },
                move |_, cx| {
                    page.update(cx, |page, cx| {
                        let previous = page.expanded.replace(id);
                        if let Some(previous) = previous {
                            if let Ok(index) = page
                                .shown
                                .binary_search_by_key(&previous, |row| row.sequence)
                            {
                                page.stream.remeasure_items(index..index + 1);
                            }
                            if previous == id {
                                page.expanded = None;
                            }
                        }
                        page.stream.remeasure_items(index..index + 1);
                        cx.notify();
                    })
                    .ok();
                },
            ))
            .into_any_element()
    }

    /// Expanded event text, selectable without collapsing the row.
    fn details(&self, entry: &Entry, cx: &Context<Self>) -> AnyElement {
        let id = entry.sequence;
        let timestamp = datetime::format(entry.timestamp, &self.zone, "%Y-%m-%d %H:%M:%S%.6f %:z");
        let timestamp_len = timestamp.len();
        let text = entry.details_with_timestamp(timestamp);
        let fence = "`".repeat(longest_backtick_run(&text).max(2) + 1);
        TextView::markdown(("log-details", id), format!("{fence}\n{text}\n{fence}"))
            .selectable(true)
            .code_block_highlighter(move |_| vec![(0..timestamp_len, datetime::emphasis())])
            .font_family(cx.theme().mono_font_family.clone())
            .text_xs()
            .into_any_element()
    }

    fn chip(&self, level: Option<Level>, cx: &Context<Self>) -> AnyElement {
        let active = level.map_or(self.levels.is_empty(), |level| self.levels.contains(&level));
        div()
            .id(level.map_or("log-level-all", |level| level.as_str()))
            .cursor_pointer()
            .child(logs_view::chip(cx.theme().is_dark(), level, active))
            .on_click(cx.listener(move |page, _, _, cx| {
                match level {
                    None => page.levels.clear(),
                    Some(level) => {
                        if let Some(index) = page.levels.iter().position(|&l| l == level) {
                            page.levels.remove(index);
                        } else {
                            page.levels.push(level);
                        }
                    }
                }
                page.refilter();
                cx.notify();
            }))
            .into_any_element()
    }

    fn toolbar(&self, cx: &Context<Self>) -> AnyElement {
        let page = cx.entity().downgrade();
        logs_view::toolbar(
            std::iter::once(self.chip(None, cx))
                .chain(LEVELS.into_iter().map(|level| self.chip(Some(level), cx))),
            Input::new(&self.search)
                .prefix(IconName::Search)
                .cleanable(true),
            Switch::new("log-follow")
                .label("Follow")
                .tooltip("Keep the newest event in view")
                .checked(self.stream.is_following_tail())
                .on_click(move |follow, _, cx| {
                    let follow = *follow;
                    if let Some(page) = page.upgrade() {
                        page.update(cx, |page, cx| {
                            if follow {
                                page.stream.set_follow_mode(FollowMode::Tail);
                                page.stream.scroll_to_end();
                            } else {
                                page.stream.set_follow_mode(FollowMode::Normal);
                            }
                            cx.notify();
                        });
                    }
                }),
            [
                Button::new("log-copy")
                    .icon(IconName::Copy)
                    .label("Copy")
                    .tooltip("Copy every shown event")
                    .cursor_pointer()
                    .disabled(self.shown.is_empty())
                    .on_click(cx.listener(|page, _, _, cx| {
                        let text = page
                            .shown
                            .iter()
                            .map(|row| row.details())
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }))
                    .into_any_element(),
                Button::new("log-clear")
                    .icon(IconName::Delete)
                    .label("Clear")
                    .tooltip("Clear the log history")
                    .cursor_pointer()
                    .disabled(self.entries.is_empty())
                    .on_click(cx.listener(|page, _, _, cx| {
                        diagnostics::clear();
                        page.poll(cx);
                    }))
                    .into_any_element(),
            ],
        )
    }
}

fn longest_backtick_run(text: &str) -> usize {
    text.split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0)
}

impl Render for LogsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(680.);
        let dark = cx.theme().is_dark();
        let summary = if self.evicted == 0 {
            format!("{} shown · {} total", self.shown.len(), self.entries.len())
        } else {
            format!(
                "{} shown · {} total · {} older discarded",
                self.shown.len(),
                self.entries.len(),
                self.evicted
            )
        };
        let empty = if self.entries.is_empty() {
            "The log history is empty."
        } else if self.shown.is_empty() {
            "No events match your filters."
        } else {
            ""
        };
        let stream = crate::components::optional(empty.is_empty().then(|| {
            let page = cx.entity();
            list(self.stream.clone(), move |index, _, cx| {
                page.update(cx, |page, cx| page.row(index, compact, cx))
            })
            .size_full()
        }));
        let header = crate::components::page_header::render(
            dark,
            "Logs",
            "Desktop diagnostics for this run",
            std::iter::empty::<gpui::AnyElement>(),
        );
        logs_view::page(
            dark,
            compact,
            &summary,
            empty,
            header,
            self.toolbar(cx),
            stream,
        )
    }
}
