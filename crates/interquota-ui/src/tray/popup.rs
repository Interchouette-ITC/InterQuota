use std::time::Duration;

use gpui::{App, Context, Div, FocusHandle, FontWeight, Window, div, prelude::*, px, relative};
use gpui_kit::component::{
    ActiveTheme,
    button::{Button, ButtonVariants},
    scroll::ScrollableElement,
};
use interquota_core::{Account, AccountStatus, Reading, UsageWindow};
use jiff::{Timestamp, tz::TimeZone};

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

fn meter(window: &UsageWindow, now: i64, cx: &App) -> Div {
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
    div()
        .h(px(ROW_HEIGHT))
        .flex_none()
        .flex()
        .flex_col()
        .justify_center()
        .gap_1()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(window.label.clone()),
        )
        .child(
            div()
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
                }),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_xs()
                .child(percent.map_or_else(|| "Unknown".into(), |p| format!("{p}% left")))
                .child(div().text_color(theme.muted_foreground).child(reset)),
        )
}

fn card(account: &Account, reading: Option<&Reading>, now: i64, cx: &App) -> Div {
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
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap_2()
        .pb_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(40.))
                .child(provider_icon(account.provider, cx).size(px(34.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(provider),
                                )
                                .when(label != provider, |row| {
                                    row.child(
                                        div()
                                            .truncate()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(label.to_owned()),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(status),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .rounded_lg()
                .bg(theme.colors.list)
                .px_3()
                .py(px(8.))
                .when(windows.is_empty(), |body| {
                    body.child(
                        div()
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .text_color(theme.muted_foreground)
                            .child("No usage recorded"),
                    )
                })
                .children(windows.iter().map(|window| meter(window, now, cx))),
        )
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let now = Timestamp::now().as_second();
        let list = div()
            .id("usage-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(div().flex().flex_col().px_3().pt_3().map(|body| {
                match &self.summary {
                    Err(_) => body.child("Could not read saved usage."),
                    Ok(rows) if rows.is_empty() => body.child(
                        "Import, connect or reconnect an account in Providers to see usage here.",
                    ),
                    Ok(rows) => body.children(
                        rows.iter()
                            .map(|(account, reading)| card(account, reading.as_ref(), now, cx)),
                    ),
                }
            }));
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
                    .h(px(38.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_1()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("tray-quit")
                            .ghost()
                            .label("Quit")
                            .cursor_pointer()
                            .on_click(|_, _, cx| cx.quit()),
                    )
                    .child(
                        Button::new("tray-close")
                            .ghost()
                            .label("Close")
                            .cursor_pointer()
                            .on_click(|_, window, _| window.remove_window()),
                    ),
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
