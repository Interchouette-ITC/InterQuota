//! Compact account profiles for the Providers list.

use gpui::{
    App, Div, FontWeight, ParentElement, Pixels, Styled, Window, div, linear_color_stop,
    linear_gradient, prelude::*, px, rgb,
};
use gpui_kit::component::{ActiveTheme, Icon, IconName};
use interquota_core::Account;

use super::account_label;

const AVATAR_SIZE: f32 = 34.;

const AVATAR_GAP: f32 = 8.;

/// Measures profile names and overflow counts in their shared row font.
pub(super) fn label_width(label: &str, window: &Window) -> Pixels {
    let mut run = window.text_style().to_run(label.len());
    run.font.weight = FontWeight::SEMIBOLD;
    let name = window
        .text_system()
        .layout_line(label, window.rem_size() * 0.875, &[run], None);
    name.width.ceil()
}

/// Includes the avatar and its gap in the space needed by a measured name.
pub(super) fn profile_width(name_width: Pixels) -> Pixels {
    px(AVATAR_SIZE + AVATAR_GAP) + name_width
}

/// Keeps the same account appearance across sign-in states.
pub(super) fn identity(account: &Account, label: &str, cx: &App) -> Div {
    div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(AVATAR_GAP))
        .child(avatar(account))
        .child(
            div()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(label.to_owned()),
        )
}

fn initials(label: &str) -> String {
    let username = label.split(['@', '·']).next().unwrap_or_default();
    username
        .split(['.', '-', '_', ' '])
        .filter_map(|word| word.chars().next())
        .filter(|ch| ch.is_alphabetic())
        .take(2)
        .flat_map(char::to_uppercase)
        .take(2)
        .collect()
}

/// Uses the same monogram in the row and its account list.
pub(super) fn avatar(account: &Account) -> Div {
    let label = account_label(account);
    let initials = initials(label);
    let fallback = initials.is_empty()
        || (!label.contains('@') && (label.contains('…') || label.contains(" · ")));
    div()
        .flex_none()
        .size(px(AVATAR_SIZE))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(0x0087_52d9), 0.),
            linear_color_stop(rgb(0x0048_218a), 1.),
        ))
        .text_color(rgb(crate::theme::WHITE))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .map(|circle| {
            if fallback {
                circle.child(Icon::new(IconName::User).size(px(18.)))
            } else {
                circle.child(initials)
            }
        })
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn monograms_use_the_name_without_the_domain_or_workspace() {
        assert_eq!(initials("alex.smith@example.invalid · Personal"), "AS");
        assert_eq!(initials("élise@example.invalid"), "É");
        assert_eq!(initials("123@example.invalid"), "");
    }
}
