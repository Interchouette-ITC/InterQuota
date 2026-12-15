use std::time::Duration;

use gpui::{App, Context, FocusHandle, FontWeight, Window, div, prelude::*, px, relative};
use gpui_kit::component::{
    ActiveTheme,
    button::{Button, ButtonVariants},
    scroll::ScrollableElement,
};
use interquota_core::{Account, AccountStatus, Reading, UsageWindow};
use jiff::{Timestamp, tz::TimeZone};

use crate::components;
use crate::providers::{account_label, name, provider_icon, status_label};

pub(super) type Summary = Result<Vec<(Account, Option<Reading>)>, String>;

const ROW_HEIGHT: f32 = 62.;
const CARD_PADDING: f32 = 80.;

pub(super) fn height(summary: &Summary) -> f32 {
    let Ok(accounts) = summary else { return 144. };
    accounts
        .iter()
        .fold(60., |height, (_, reading)| {
            let rows = reading.as_ref().map_or(0, |r| r.windows.len());
            height
                + CARD_PADDING
                + if rows == 0 {
                    26.
                } else {
                    f32::from(u16::try_from(rows).unwrap_or(u16::MAX)) * ROW_HEIGHT
                }
        })
        .max(144.)
}

pub(super) struct Popup {
    summary: Summary,
    focus: FocusHandle,
}

impl Popup {
    pub(super) fn new(summary: Summary, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            }
        })
        .detach();
        Self { summary, focus }
    }
}

fn local_time(seconds: i64) -> String {
    Timestamp::from_second(seconds).map_or_else(
        |_| "unknown time".into(),
        |t| {
            t.to_zoned_datetime(TimeZone::system())
                .strftime("%-d %b %H:%M")
                .to_string()
        },
    )
}

fn remaining(window: &UsageWindow, now: i64) -> Option<u8> {
    window
        .remaining_percent
        .filter(|p| *p <= 100 && window.resets_at.is_none_or(|t| t > now))
}

fn meter(window: &UsageWindow, now: i64, cx: &App) -> gpui::AnyElement {
    let theme = cx.theme();
    let percent = remaining(window, now);
    let reset = match window.resets_at {
        Some(t) if t <= now => "Reset passed".into(),
        Some(t) => format!("Resets {}", local_time(t)),
        None => "Reset unknown".into(),
    };
    let color = match percent {
        Some(0..=10) => theme.danger,
        Some(11..=25) => theme.warning,
        _ => theme.primary,
    };
    let bar = div()
        .h(px(5.))
        .w_full()
        .rounded_full()
        .bg(theme.border)
        .when_some(percent, |bar, p| {
            bar.child(
                div()
                    .h_full()
                    .rounded_full()
                    .bg(color)
                    .w(relative(f32::from(p) / 100.)),
            )
        });
    components::usage_meter::render(
        theme.is_dark(),
        percent.map_or_else(|| "Unknown".into(), |p| format!("{p}% left")),
        reset,
        div()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .child(window.label.clone()),
        bar,
    )
}

fn card(account: &Account, reading: Option<&Reading>, now: i64, cx: &App) -> gpui::AnyElement {
    let theme = cx.theme();
    let provider = name(account.provider);
    let label = account_label(account);
    let windows = reading.map_or(&[][..], |r| r.windows.as_slice());
    let status = match (account.status, reading) {
        (AccountStatus::Ready, Some(r)) => format!("Saved {}", local_time(r.observed_at)),
        (status, Some(r)) => format!(
            "{} · Saved {}",
            status_label(status),
            local_time(r.observed_at)
        ),
        (status, None) => status_label(status).to_owned(),
    };
    let label = (label != provider).then(|| {
        div()
            .truncate()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(label.to_owned())
    });
    let identity = components::usage_identity::render(
        theme.is_dark(),
        provider,
        status,
        components::optional(label),
    );
    let meters = windows.iter().map(|window| meter(window, now, cx));
    components::usage_card::render(
        theme.is_dark(),
        windows.is_empty(),
        provider_icon(account.provider, cx).size(px(34.)),
        div().min_w_0().flex_1().child(identity),
        div().flex().flex_col().children(meters),
    )
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let now = Timestamp::now().as_second();
        let rows = self.summary.as_deref().unwrap_or_default();
        let cards = rows
            .iter()
            .map(|(account, reading)| card(account, reading.as_ref(), now, cx));
        let list = div()
            .id("usage-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(components::usage_popup::render(
                self.summary.is_err(),
                rows.is_empty(),
                div().flex().flex_col().children(cards),
            ));
        let footer = components::popup_footer::render(
            Button::new("tray-quit")
                .ghost()
                .label("Quit")
                .cursor_pointer()
                .on_click(|_, _, cx| cx.quit()),
            Button::new("tray-close")
                .ghost()
                .label("Close")
                .cursor_pointer()
                .on_click(|_, window, _| window.remove_window()),
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(|event, window, _| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .border_1()
            .border_color(theme.border)
            .child(list)
            .child(
                div()
                    .flex_none()
                    .h(px(38.))
                    .border_t_1()
                    .border_color(theme.border)
                    .child(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_or_unknown_readings_do_not_show_a_live_percentage() {
        let reading = UsageWindow::new("Weekly", Some(0), Some(42));
        assert_eq!(remaining(&reading, 41), Some(0));
        assert_eq!(remaining(&reading, 42), None);
        assert_eq!(
            remaining(&UsageWindow::new("Session", None, None), 41),
            None
        );
        assert_eq!(
            remaining(&UsageWindow::new("Session", Some(101), None), 41),
            None
        );
    }
}
