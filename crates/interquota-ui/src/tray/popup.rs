use std::{collections::HashSet, time::Duration};

use gpui::{Context, FocusHandle, Window, WindowHandle, div, prelude::*};
use gpui_kit::component::{
    ActiveTheme, Root,
    button::{Button, ButtonVariants},
    switch::Switch,
};

use crate::components;
use crate::preferences::{ProviderOrder, QuotaDisplay, Surface, Views};
use crate::usage::{self, Overview};

pub(super) use crate::usage::Summary;

const GAUGES_PER_PAGE: usize = 5;

pub(super) struct Popup {
    summary: Summary,
    dashboard: WindowHandle<Root>,
    focus: FocusHandle,
    overview_page: usize,
    /// Accounts toggled away from the saved card details default.
    toggled: HashSet<String>,
    cards_expanded: bool,
}

impl Popup {
    pub(super) fn new(
        summary: Summary,
        dashboard: WindowHandle<Root>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        window.set_window_title("InterQuota Usage");
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_window_activation(window, |_, window, cx| {
            if !window.is_window_active() {
                // A tray press may blur the popup before the button event arrives.
                // Keep it available for that toggle, and only dismiss this window.
                cx.spawn_in(window, async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    let _ = cx.update(|window, _| {
                        if !window.is_window_active() {
                            window.remove_window();
                        }
                    });
                })
                .detach();
                cx.observe_global::<Views>(|popup, cx| {
                    popup.overview_page = 0;
                    cx.notify();
                })
                .detach();
            }
        })
        .detach();
        Self {
            summary,
            dashboard,
            focus,
            overview_page: 0,
            toggled: HashSet::new(),
            cards_expanded: Surface::Tray.cards_expanded(cx),
        }
    }
}

impl Popup {
    fn footer(cx: &Context<Self>) -> gpui::AnyElement {
        let display = Surface::Tray.display(cx);
        components::popup_footer::render(
            cx.theme().is_dark(),
            Button::new("tray-quit")
                .ghost()
                .label("Quit")
                .cursor_pointer()
                .on_click(|_, _, cx| cx.quit()),
            Switch::new("tray-quota-used")
                .label(match display {
                    QuotaDisplay::Left => "Left",
                    QuotaDisplay::Used => "Used",
                })
                .tooltip("Switch between remaining and used quota")
                .checked(display == QuotaDisplay::Used)
                .on_click(cx.listener(|_, used: &bool, _, cx| {
                    let display = if *used {
                        QuotaDisplay::Used
                    } else {
                        QuotaDisplay::Left
                    };
                    Surface::Tray.set_display(display, cx);
                    cx.notify();
                })),
            Button::new("tray-close")
                .ghost()
                .label("Close")
                .cursor_pointer()
                .on_click(cx.listener(|popup, _, window, cx| {
                    window.remove_window();
                    super::close_dashboard(popup.dashboard, cx);
                })),
        )
    }
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.summary.as_deref().unwrap_or_default();
        let display = Surface::Tray.display(cx);
        let cards_expanded = Surface::Tray.cards_expanded(cx);
        if cards_expanded != self.cards_expanded {
            self.cards_expanded = cards_expanded;
            self.toggled.clear();
        }
        let overview = Overview::new(rows, Surface::Tray.order(cx), ProviderOrder::current(cx));
        let cards = rows.iter().map(|(account, reading)| {
            let id = account.id.clone();
            let toggle = cx.listener(move |popup: &mut Self, _, _, cx| {
                if !popup.toggled.remove(&id) {
                    popup.toggled.insert(id.clone());
                }
                cx.notify();
            });
            let expanded = self.cards_expanded != self.toggled.contains(&account.id);
            usage::tray_card(account, reading, display, expanded, toggle, cx)
        });
        let show_page = |target| -> usage::ClickHandler {
            Box::new(cx.listener(move |popup: &mut Self, _, _, cx| {
                popup.overview_page = target;
                cx.notify();
            }))
        };
        let overview =
            overview.render(self.overview_page, GAUGES_PER_PAGE, display, &show_page, cx);
        let list = components::scroll(
            "usage-list",
            components::usage_popup::render(
                self.summary.is_err(),
                rows.is_empty(),
                overview,
                cards,
            ),
        )
        .scroll_bounce(false);
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(|event, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
            .child(components::popup_window::render(
                cx.theme().is_dark(),
                list,
                Self::footer(cx),
            ))
    }
}
