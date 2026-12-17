//! Saved usage views shared by Home and the tray popup.
use gpui::{AnyElement, App, ClickEvent, SharedString, Window, prelude::*};
use gpui_kit::component::{
    ActiveTheme, Disableable, IconName, Sizable,
    button::{Button, ButtonVariants},
};
use interquota_core::display::WindowName;
use interquota_core::{Account, AccountStatus, Provider, Reading, UsageWindow};
use jiff::Timestamp;

use crate::preferences::{OverviewOrder, ProviderOrder, QuotaDisplay, Surface};
use crate::providers::{account_label, name, provider_icon, reorder, status_label};
use crate::{components, datetime, quota};

/// Per-account usage summary for overview cards.
pub type Summary = Result<Vec<(Account, Reading)>, String>;

/// Returns the click handler that shows an overview page.
pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// Handler factory for overview page buttons.
///
/// [`Overview::render`] calls this while building enabled page buttons; the
/// returned [`ClickHandler`] runs on click. Calling the factory itself is not a
/// page-change notification.
pub type PageListener<'a> = &'a dyn Fn(usize) -> ClickHandler;

/// `strftime` pattern for displaying reset dates.
pub const TIME_PATTERN: &str = "%-d %b %H:%M";

/// Aggregated overview of provider quotas.
#[derive(Default)]
pub struct Overview {
    providers: Vec<(Provider, u8)>,
    next_reset: Option<(Timestamp, Provider)>,
}

impl Overview {
    pub fn new(
        rows: &[(Account, Reading)],
        order: OverviewOrder,
        providers: ProviderOrder,
    ) -> Self {
        Self::of(
            rows.iter().map(|(account, reading)| (account, reading)),
            order,
            providers,
        )
    }

    /// Builds the overview from current windows; a reset already passed is stale.
    pub fn of<'a>(
        rows: impl IntoIterator<Item = (&'a Account, &'a Reading)>,
        order: OverviewOrder,
        providers: ProviderOrder,
    ) -> Self {
        let now = Timestamp::now().as_second();
        let mut overview = Self::from_windows(rows.into_iter().flat_map(|(account, reading)| {
            reading
                .windows
                .iter()
                .filter(move |window| window.resets_at.is_none_or(|reset| reset > now))
                .map(|window| (account.provider, window))
        }));
        overview.sort(order, providers);
        overview
    }

    fn from_windows<'a>(windows: impl Iterator<Item = (Provider, &'a UsageWindow)>) -> Self {
        let mut overview = Self::default();
        for (provider, window) in windows {
            let Some(percent) = window.remaining_percent else {
                continue;
            };
            if let Some((_, lowest)) = overview.providers.iter_mut().find(|(p, _)| *p == provider) {
                *lowest = (*lowest).min(percent);
            } else {
                overview.providers.push((provider, percent));
            }
            if let Some(reset) = window
                .resets_at
                .and_then(|time| Timestamp::from_second(time).ok())
                && overview.next_reset.is_none_or(|(next, _)| reset < next)
            {
                overview.next_reset = Some((reset, provider));
            }
        }
        overview
    }

    fn sort(&mut self, order: OverviewOrder, providers: ProviderOrder) {
        match order {
            OverviewOrder::LowestFirst => self.providers.sort_by_key(|&(_, percent)| percent),
            OverviewOrder::HighestFirst => self
                .providers
                .sort_by_key(|&(_, percent)| std::cmp::Reverse(percent)),
            OverviewOrder::WindowOrder => self
                .providers
                .sort_by_key(|&(provider, _)| providers.rank(provider)),
        }
    }

    pub fn pages(&self, per_page: usize) -> usize {
        self.providers.len().div_ceil(per_page).max(1)
    }

    /// Renders one page of gauges; `on_page` is only used when there are several pages.
    pub fn render(
        &self,
        page: usize,
        per_page: usize,
        display: QuotaDisplay,
        on_page: PageListener<'_>,
        cx: &App,
    ) -> AnyElement {
        let pages = self.pages(per_page);
        let page = page.min(pages - 1);
        let visible = self.providers.iter().skip(page * per_page).take(per_page);
        let shown = visible.len();
        let gauges = visible
            .map(|&(provider, percent)| gauge(provider, percent, display, cx))
            .collect::<Vec<_>>();
        // Keep gauges aligned on a partially filled last page.
        let padding = if pages > 1 { per_page - shown } else { 0 };
        let arrow = |id: &'static str, icon, label: &'static str, target: Option<usize>| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(icon)
                .accessibility_label(label)
                .disabled(target.is_none())
                .when_some(target, |button, target| {
                    button.cursor_pointer().on_click(on_page(target))
                })
        };
        let carousel = components::overview_carousel::render(
            pages > 1,
            arrow(
                "overview-previous",
                IconName::ChevronLeft,
                "Previous providers",
                page.checked_sub(1),
            ),
            gauges,
            padding,
            arrow(
                "overview-next",
                IconName::ChevronRight,
                "Next providers",
                (page + 1 < pages).then_some(page + 1),
            ),
        );
        self.frame(Surface::Tray, display, carousel, cx)
    }

    /// Renders every provider as a row, for the Home sidebar.
    pub fn sidebar(&self, display: QuotaDisplay, cx: &App) -> AnyElement {
        let rows = self
            .providers
            .iter()
            .map(|&(provider, remaining)| {
                components::overview_row::render(
                    provider_icon(provider, 18., cx),
                    components::truncated(name(provider)),
                    &format!("{}%", display.shown(remaining)),
                    quota::color(remaining),
                    quota::bar(remaining, display, cx),
                )
            })
            .collect();
        let list = components::overview_list::render(cx.theme().is_dark(), rows);
        self.frame(Surface::Home, display, list, cx)
    }

    /// The overview box: title, order switch, caption, `body` and next reset.
    fn frame(
        &self,
        surface: Surface,
        display: QuotaDisplay,
        body: impl IntoElement,
        cx: &App,
    ) -> AnyElement {
        let order = surface.order(cx);
        let label = order.label(display, ProviderOrder::current(cx));
        let switch = Button::new("overview-order")
            .ghost()
            .xsmall()
            .map(|button| match surface {
                Surface::Tray => button.label(label).tooltip("Cycle overview order"),
                // The Home sidebar is narrow: show the order as an icon.
                Surface::Home => button
                    .icon(match order {
                        OverviewOrder::LowestFirst => IconName::SortAscending,
                        OverviewOrder::HighestFirst => IconName::SortDescending,
                        OverviewOrder::WindowOrder => IconName::ChevronsUpDown,
                    })
                    .accessibility_label(label)
                    .tooltip(format!("{label} · click to cycle")),
            })
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                surface.set_order(surface.order(cx).next(), cx);
            });
        let reset = self.next_reset.map(|(reset, provider)| {
            datetime::reset_label(
                "next-reset",
                format!("Next reset: {} ·", name(provider)),
                reset,
                TIME_PATTERN,
            )
        });
        components::quota_overview::render(
            cx.theme().is_dark(),
            match (surface, display) {
                (Surface::Home, _) => label,
                (Surface::Tray, QuotaDisplay::Left) => "Lowest remaining quota per provider",
                (Surface::Tray, QuotaDisplay::Used) => "Highest usage per provider",
            },
            switch,
            body,
            reset,
        )
    }
}

fn gauge(provider: Provider, remaining: u8, display: QuotaDisplay, cx: &App) -> AnyElement {
    components::quota_gauge::render(
        provider.slug(),
        name(provider),
        cx.theme().is_dark(),
        display.shown(remaining),
        quota::color(remaining),
        provider_icon(provider, 24., cx),
    )
}

fn window_name(provider: Provider, label: &str) -> WindowName {
    interquota_core::display::window_name(provider, label)
}

/// A meter's percentage text and its quota color, below the bar on the right.
fn percent(remaining: u8, display: QuotaDisplay) -> (String, &'static str) {
    (
        format!("{}% {}", display.shown(remaining), display.name()),
        quota::color(remaining),
    )
}

/// The time left until a window resets, or why it is not known.
fn left_text(window: &UsageWindow, now: Timestamp) -> String {
    interquota_core::display::reset_description(window, now.as_second())
}

fn repeated_time_left(
    previous: Option<(Option<&str>, &str)>,
    group: Option<&str>,
    left: &str,
) -> bool {
    previous.is_some_and(|(previous_group, text)| previous_group == group && text == left)
}

/// A Home meter; `left` is `None` when the meter above already says it.
fn meter(
    id: &str,
    window: &UsageWindow,
    name: WindowName,
    left: Option<&str>,
    display: QuotaDisplay,
    cx: &App,
) -> AnyElement {
    let available = window
        .remaining_percent
        .map(|remaining| percent(remaining, display));
    let bar = window.remaining_percent.map_or_else(
        || quota::track(cx),
        |remaining| quota::bar(remaining, display, cx),
    );
    let reset_at = window
        .resets_at
        .and_then(|time| Timestamp::from_second(time).ok());
    let reset = reset_at.map(|time| {
        let id = SharedString::from(format!("reset-{id}-{}", window.label));
        datetime::reset_label(id, "", time, TIME_PATTERN)
    });
    components::usage_meter::render(
        cx.theme().is_dark(),
        components::truncated(name.name),
        reset,
        bar,
        left,
        available
            .as_ref()
            .map(|(text, color)| (text.as_str(), *color)),
    )
}

/// The state that keeps an account from reporting usage, with the reason.
fn problem(account: &Account) -> Option<(&'static str, &str)> {
    (!matches!(
        account.status,
        AccountStatus::Ready | AccountStatus::Imported
    ))
    .then(|| {
        (
            status_label(account.status),
            account.error.as_deref().unwrap_or_default(),
        )
    })
}

fn usage_account_label(label: &str) -> &str {
    label.split_once(" · ").map_or(label, |(name, _)| name)
}

fn usage_plan_label(provider: Provider, plan: &str) -> Option<String> {
    let plan = match provider {
        Provider::Antigravity => without_word(plan, "Antigravity"),
        Provider::Kiro => {
            let plan = without_word(plan, "Kiro");
            if plan.chars().any(char::is_lowercase) {
                plan
            } else {
                plan.split_whitespace()
                    .map(|word| capitalize_plan(&word.to_lowercase()))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        }
        _ => plan.to_owned(),
    };
    (!plan.is_empty()).then(|| capitalize_plan(&plan))
}

fn without_word(plan: &str, word: &str) -> String {
    plan.split_whitespace()
        .filter(|part| !part.eq_ignore_ascii_case(word))
        .collect::<Vec<_>>()
        .join(" ")
}

fn capitalize_plan(plan: &str) -> String {
    let mut chars = plan.chars();
    chars
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(chars)
        .collect()
}

/// When usage was saved, followed by the plan and account name.
fn identity(account: &Account, reading: Option<&Reading>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let provider = name(account.provider);
    let label = usage_account_label(account_label(account));
    let status = match account.status {
        AccountStatus::Ready => "Saved".to_owned(),
        status => format!("{} · Saved", status_label(status)),
    };
    let saved_at = reading
        .and_then(|reading| Timestamp::from_second(reading.observed_at).ok())
        .map(|time| datetime::format_local(time, TIME_PATTERN));
    let status = match (reading, &saved_at) {
        (None, _) => "No usage saved yet".to_owned(),
        (Some(_), None) => format!("{status} unknown time"),
        (Some(_), Some(_)) => status,
    };
    let plan = reading
        .and_then(|reading| reading.plan.as_deref())
        .and_then(|plan| usage_plan_label(account.provider, plan));
    let label = (label != provider
        && !plan
            .as_deref()
            .is_some_and(|plan| plan.eq_ignore_ascii_case(label)))
    .then(|| components::truncated(label.to_owned()));
    components::usage_identity::render(
        theme.is_dark(),
        provider,
        datetime::label(status, saved_at),
        plan.map(components::truncated),
        label,
    )
}

/// The chevron that shows or hides the folded quotas named in `names`.
fn fold_toggle(
    account: &Account,
    names: &str,
    expanded: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(SharedString::from(format!("expand-{}", account.id)))
        .ghost()
        .xsmall()
        .icon(if expanded {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        })
        .tooltip(if expanded {
            format!("Hide {names}")
        } else {
            format!("Show {names}")
        })
        .cursor_pointer()
        .on_click(on_toggle)
}

/// A window's remaining share while it is current: reported, and its reset
/// not yet passed.
fn current(window: &UsageWindow, now: i64) -> Option<u8> {
    window
        .remaining_percent
        .filter(|_| window.resets_at.is_none_or(|reset| reset > now))
}

/// The tray's compact meter for a current quota: label, percentage, reset
/// date and bar; `left` is `None` when the meter above already says it.
fn tray_meter(
    id: &str,
    window: &UsageWindow,
    remaining: u8,
    left: Option<&str>,
    display: QuotaDisplay,
    cx: &App,
) -> AnyElement {
    let reset_at = window
        .resets_at
        .and_then(|time| Timestamp::from_second(time).ok());
    let reset = reset_at.map(|time| {
        let id = SharedString::from(format!("reset-{id}-{}", window.label));
        datetime::reset_label(id, "", time, TIME_PATTERN)
    });
    let (available, color) = percent(remaining, display);
    components::usage_meter::render(
        cx.theme().is_dark(),
        components::truncated(tray_label(&window.label)),
        reset,
        quota::bar(remaining, display, cx),
        left,
        Some((available.as_str(), color)),
    )
}

/// A tray label with its period spelled out, e.g. `Claude/GPT Wk` reads
/// `Claude/GPT Weekly`.
fn tray_label(label: &str) -> String {
    let (prefix, token) = label
        .rsplit_once(' ')
        .map_or(("", label), |(prefix, token)| (prefix, token));
    let token = match token {
        "Wk" => "Weekly",
        "Mo" => "Monthly",
        token => token,
    };
    if prefix.is_empty() {
        token.to_owned()
    } else {
        format!("{prefix} {token}")
    }
}

/// Whether a card always shows this window: Copilot's premium
/// requests, both the 5h and weekly windows when an account has the pair,
/// otherwise the account's first window.
fn primary(provider: Provider, windows: &[&UsageWindow], index: usize) -> bool {
    let has = |label: &str| windows.iter().any(|window| window.label == label);
    let label = windows[index].label.as_str();
    if provider == Provider::GithubCopilot && has("Premium") {
        label == "Premium"
    } else if has("5h") && has("Wk") {
        matches!(label, "5h" | "Wk")
    } else {
        index == 0
    }
}

/// One account in the tray popup: its main current quotas, with the others
/// behind the chevron. Unreported or past-reset quotas are left out.
pub fn tray_card(
    account: &Account,
    reading: &Reading,
    display: QuotaDisplay,
    expanded: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let now = Timestamp::now().as_second();
    let reported = reading
        .windows
        .iter()
        .filter(|window| current(window, now).is_some())
        .collect::<Vec<_>>();
    let (first, rest): (Vec<_>, Vec<_>) = reported
        .iter()
        .enumerate()
        .partition(|(index, _)| primary(account.provider, &reported, *index));
    let toggle = (!rest.is_empty()).then(|| {
        let names = rest
            .iter()
            .map(|(_, window)| tray_label(&window.label))
            .collect::<Vec<_>>()
            .join(", ");
        fold_toggle(account, &names, expanded, on_toggle)
    });
    // Meters sharing a reset say the time left once.
    let mut previous = None;
    let meters = first
        .into_iter()
        .chain(rest.into_iter().filter(|_| expanded))
        .filter_map(|(_, window)| {
            let remaining = current(window, now)?;
            // Tray windows are current, so a known reset is still ahead.
            let left = window
                .resets_at
                .and_then(|time| Timestamp::from_second(time).ok())
                .map(|time| datetime::time_left(time, Timestamp::now()));
            let repeated = left.is_some() && left == previous;
            let meter = tray_meter(
                &account.id,
                window,
                remaining,
                left.as_deref().filter(|_| !repeated),
                display,
                cx,
            );
            previous = left;
            Some(meter)
        })
        .collect::<Vec<_>>();
    components::usage_card::render(
        cx.theme().is_dark(),
        false,
        components::usage_card::leading(
            provider_icon(account.provider, 34., cx),
            identity(account, Some(reading), cx),
        ),
        None::<AnyElement>,
        toggle,
        meters,
    )
}

/// One account on Home with every saved quota, its notes and errors.
/// `on_toggle` shows or hides the folded quotas; `refresh` sits in the header.
pub fn card(
    account: &Account,
    reading: Option<&Reading>,
    display: QuotaDisplay,
    expanded: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    refresh: impl IntoElement,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let now = Timestamp::now();
    let windows = reading.map_or_else(Vec::new, |reading| reading.windows.iter().collect());
    let (main, folded): (Vec<_>, Vec<_>) = windows
        .iter()
        .enumerate()
        .partition(|(index, _)| primary(account.provider, &windows, *index));
    let toggle = (!folded.is_empty()).then(|| {
        let names = folded
            .iter()
            .map(|(_, window)| window_name(account.provider, &window.label).name)
            .collect::<Vec<_>>()
            .join(", ");
        fold_toggle(account, &names, expanded, on_toggle)
    });
    let shown = main
        .into_iter()
        .chain(folded.into_iter().filter(|_| expanded))
        .map(|(_, window)| *window);
    let mut body = Vec::new();
    let mut group = None;
    let mut previous: Option<(Option<&str>, String)> = None;
    for window in shown {
        let name = window_name(account.provider, &window.label);
        if let Some(heading) = name.group.filter(|_| name.group != group) {
            group = name.group;
            body.push(components::usage_heading::render(heading));
        }
        // A group's meters usually share a reset; say it once.
        let left = left_text(window, now);
        let repeated = repeated_time_left(
            previous
                .as_ref()
                .map(|(previous_group, text)| (*previous_group, text.as_str())),
            name.group,
            &left,
        );
        let shown_group = name.group;
        body.push(meter(
            &account.id,
            window,
            name,
            (!repeated).then_some(left.as_str()),
            display,
            cx,
        ));
        previous = Some((shown_group, left));
    }
    let dark = theme.is_dark();
    let note = reading
        .map_or(Some("Refresh to read this account's usage."), |reading| {
            reading.note.as_deref()
        })
        .map(|note| components::usage_note::render(dark, note));
    let problem = problem(account)
        .map(|(title, reason)| components::usage_problem::render(dark, title, reason));
    components::usage_card::render(
        dark,
        true,
        reorder::account_handle(
            account,
            components::usage_card::leading(
                reorder::grip_icon(account.provider, 34., cx),
                identity(account, reading, cx),
            ),
        ),
        Some(refresh),
        toggle,
        body.into_iter().chain(note).chain(problem),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_plan_omits_the_repeated_provider_name() {
        assert_eq!(
            usage_plan_label(Provider::Antigravity, "Google Antigravity Pro").as_deref(),
            Some("Google Pro")
        );
        assert_eq!(usage_plan_label(Provider::Antigravity, "Antigravity"), None);
    }

    #[test]
    fn plan_names_start_with_a_capital_letter() {
        assert_eq!(
            usage_plan_label(Provider::Codex, "plus").as_deref(),
            Some("Plus")
        );
        assert_eq!(
            usage_plan_label(Provider::Claude, "pro").as_deref(),
            Some("Pro")
        );
        assert_eq!(
            usage_plan_label(Provider::Kiro, "FREE").as_deref(),
            Some("Free")
        );
        assert_eq!(
            usage_plan_label(Provider::Kiro, "PRO PLUS").as_deref(),
            Some("Pro Plus")
        );
        assert_eq!(
            usage_plan_label(Provider::Kiro, "KIRO FREE").as_deref(),
            Some("Free")
        );
        assert_eq!(
            usage_plan_label(Provider::Antigravity, "google ai pro").as_deref(),
            Some("Google ai pro")
        );
    }

    #[test]
    fn usage_cards_omit_account_scopes() {
        assert_eq!(
            usage_account_label("alex@example.invalid · …12345678"),
            "alex@example.invalid"
        );
        assert_eq!(
            usage_account_label("alex@example.invalid · Personal"),
            "alex@example.invalid"
        );
        assert_eq!(
            usage_account_label("Codex workspace · …12345678"),
            "Codex workspace"
        );
        assert_eq!(usage_account_label("alex"), "alex");
    }

    #[test]
    fn overview_uses_each_providers_lowest_quota_and_the_earliest_known_reset() {
        let windows = [
            (
                Provider::Grok,
                UsageWindow::new("Weekly", Some(90), Some(80)),
            ),
            (
                Provider::Codex,
                UsageWindow::new("Session", Some(50), Some(40)),
            ),
            (Provider::Grok, UsageWindow::new("Credit", Some(0), None)),
            (
                Provider::Claude,
                UsageWindow::new("Unknown", None, Some(20)),
            ),
        ];
        let overview =
            Overview::from_windows(windows.iter().map(|(provider, window)| (*provider, window)));
        assert_eq!(
            overview.providers,
            [(Provider::Grok, 0), (Provider::Codex, 50)]
        );
        assert_eq!(
            overview.next_reset,
            Some((Timestamp::from_second(40).unwrap(), Provider::Codex))
        );
    }

    #[test]
    fn tray_cards_lead_with_one_quota_and_spell_out_periods() {
        let windows = |labels: &[&str]| {
            labels
                .iter()
                .map(|label| UsageWindow::new(*label, Some(50), None))
                .collect::<Vec<_>>()
        };
        let shown = |provider, labels: &[&str]| {
            let windows = windows(labels);
            let windows = windows.iter().collect::<Vec<_>>();
            (0..windows.len())
                .filter(|index| primary(provider, &windows, *index))
                .map(|index| windows[index].label.clone())
                .collect::<Vec<_>>()
        };
        let copilot = ["Completions", "Chat", "Premium"];
        assert_eq!(shown(Provider::GithubCopilot, &copilot), ["Premium"]);
        let codex = ["5h", "Wk", "Spark 5h"];
        assert_eq!(shown(Provider::Codex, &codex), ["5h", "Wk"]);
        let antigravity = ["Wk", "Claude/GPT Wk"];
        assert_eq!(shown(Provider::Antigravity, &antigravity), ["Wk"]);
        assert_eq!(tray_label("Wk"), "Weekly");
        assert_eq!(tray_label("Claude/GPT Wk"), "Claude/GPT Weekly");
        assert_eq!(tray_label("5h"), "5h");
    }

    #[test]
    fn window_names_read_like_the_provider_dashboards() {
        let named = |provider, label| {
            let name = window_name(provider, label);
            (name.group, name.name)
        };
        assert_eq!(
            named(Provider::Codex, "5h"),
            (None, "5 Hour Limit".to_owned())
        );
        assert_eq!(
            named(Provider::Antigravity, "Wk"),
            (Some("Gemini models"), "Weekly Limit".to_owned())
        );
        assert_eq!(
            named(Provider::Antigravity, "Claude/GPT 5h"),
            (Some("Claude and GPT models"), "5 Hour Limit".to_owned())
        );
        assert_eq!(
            named(Provider::Codex, "2d"),
            (None, "2 Day Limit".to_owned())
        );
        assert_eq!(named(Provider::Cursor, "Auto").1, "Auto + Composer");
        assert_eq!(
            named(Provider::GithubCopilot, "Premium").1,
            "Premium requests"
        );
        assert_eq!(
            named(Provider::Kiro, "Credits"),
            (None, "Credits".to_owned())
        );
    }

    #[test]
    fn home_hides_repeated_time_left_for_ungrouped_windows() {
        assert!(repeated_time_left(
            Some((None, "2 days 9 hours left")),
            None,
            "2 days 9 hours left",
        ));
        assert!(!repeated_time_left(
            Some((None, "2 days 9 hours left")),
            Some("Gemini models"),
            "2 days 9 hours left",
        ));
    }

    #[test]
    fn overview_order_sorts_gauges() {
        let mut overview = Overview {
            providers: vec![
                (Provider::Grok, 6),
                (Provider::Codex, 0),
                (Provider::Claude, 40),
            ],
            next_reset: None,
        };
        let order = ProviderOrder::default();
        overview.sort(OverviewOrder::LowestFirst, order);
        assert_eq!(
            overview.providers,
            [
                (Provider::Codex, 0),
                (Provider::Grok, 6),
                (Provider::Claude, 40)
            ]
        );
        overview.sort(OverviewOrder::HighestFirst, order);
        assert_eq!(overview.providers[0], (Provider::Claude, 40));
        overview.sort(OverviewOrder::WindowOrder, order);
        assert_eq!(
            overview.providers,
            [
                (Provider::Claude, 40),
                (Provider::Codex, 0),
                (Provider::Grok, 6)
            ]
        );
    }
}
