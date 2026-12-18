//! GPUI-free labels and reset copy shared by CLI, MCP, and the desktop UI.

use crate::model::{Account, AccountStatus, Provider, UsageWindow};

/// Human-readable provider name.
#[must_use]
pub const fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::GithubCopilot => "GitHub Copilot",
        Provider::Codex => "Codex",
        Provider::Antigravity => "Antigravity",
        Provider::Claude => "Claude",
        Provider::Kiro => "Kiro",
        Provider::Cursor => "Cursor",
        Provider::Grok => "Grok",
        Provider::OpencodeGo => "OpenCode Go",
        Provider::Kimi => "Kimi",
        Provider::Mistral => "Mistral",
    }
}

/// Short provider description for lists and help text.
#[must_use]
pub const fn provider_description(provider: Provider) -> &'static str {
    match provider {
        Provider::GithubCopilot => "AI coding assistance from GitHub.",
        Provider::Codex => "OpenAI's coding agent for development tasks.",
        Provider::Antigravity => "Google's agentic development environment.",
        Provider::Claude => "Anthropic's Claude Code assistant.",
        Provider::Kiro => "AI-assisted development with Kiro.",
        Provider::Cursor => "The AI-powered code editor.",
        Provider::Grok => "xAI's Grok command-line assistant.",
        Provider::OpencodeGo => "OpenCode's Go subscription.",
        Provider::Kimi => "Moonshot AI's Kimi coding assistant.",
        Provider::Mistral => "Mistral's Vibe CLI and Desktop assistant.",
    }
}

/// Account status label shown in lists and diagnostics.
#[must_use]
pub const fn status_label(status: AccountStatus) -> &'static str {
    match status {
        AccountStatus::Ready => "Ready",
        AccountStatus::Missing | AccountStatus::Unauthorized => "Sign-in required",
        AccountStatus::Expired => "Session expired",
        AccountStatus::Unavailable => "Unavailable",
        AccountStatus::InvalidData => "Check sign-in",
        AccountStatus::Imported => "Imported",
    }
}

/// Prefer the saved account label; fall back to the provider name.
#[must_use]
pub fn account_label(account: &Account) -> &str {
    account
        .label
        .as_deref()
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| provider_name(account.provider))
}

/// How healthy remaining quota is when judged in thirds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaLevel {
    /// More than two thirds remaining.
    Good,
    /// Between one and two thirds remaining.
    Low,
    /// One third or less remaining.
    Critical,
}

impl QuotaLevel {
    /// Classifies remaining percent into thirds.
    #[must_use]
    pub const fn of(remaining: u8) -> Self {
        match remaining {
            0..=33 => Self::Critical,
            34..=66 => Self::Low,
            _ => Self::Good,
        }
    }
}

/// Expanded window title derived from a short provider label.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowName {
    /// Optional model-group heading shown above the meter.
    pub group: Option<&'static str>,
    /// Display name for the usage window.
    pub name: String,
}

/// Names a rolling window from its short label, such as `5h`, `Wk` or `2d`.
#[must_use]
pub fn period_name(token: &str) -> Option<String> {
    match token {
        "5h" => Some("5 Hour Limit".to_owned()),
        "Wk" => Some("Weekly Limit".to_owned()),
        "Mo" => Some("Monthly Limit".to_owned()),
        _ => {
            let (count, unit) = token.split_at(token.len().checked_sub(1)?);
            let count: u32 = count.parse().ok()?;
            let unit = match unit {
                "h" => "Hour",
                "d" => "Day",
                _ => return None,
            };
            Some(format!("{count} {unit} Limit"))
        }
    }
}

/// Turns a stored window label into a readable title.
#[must_use]
pub fn window_name(provider: Provider, label: &str) -> WindowName {
    let (prefix, token) = label
        .rsplit_once(' ')
        .map_or((None, label), |(prefix, token)| (Some(prefix), token));
    if let Some(name) = period_name(token) {
        let group = match prefix {
            Some("Claude/GPT") => Some("Claude and GPT models"),
            Some("Argon") => Some("Argon models"),
            Some("Gemini") => Some("Gemini models"),
            None if provider == Provider::Antigravity => Some("Gemini models"),
            _ => None,
        };
        if prefix.is_none() || group.is_some() {
            return WindowName { group, name };
        }
    }
    let name = match (provider, label) {
        (Provider::Cursor, "Plan") => "Total usage",
        (Provider::Cursor, "Auto") => "Auto + Composer",
        (Provider::Cursor, "API") => "API usage",
        (Provider::GithubCopilot, "Premium") => "Premium requests",
        (Provider::GithubCopilot, "Chat") => "Chat messages",
        (Provider::GithubCopilot, "Completions") => "Inline suggestions",
        (_, "Credit") => "Credits",
        _ => label,
    };
    WindowName {
        group: None,
        name: name.to_owned(),
    }
}

/// Days and hours from `now` until `reset`, e.g. "2 days 5 hours left".
#[must_use]
pub fn time_left(reset_unix: i64, now_unix: i64) -> String {
    let hours = (reset_unix - now_unix).max(0) / 3600;
    let (days, hours) = (hours / 24, hours % 24);
    let unit = |n: i64, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    match (days, hours) {
        (0, 0) => "Less than an hour left".to_owned(),
        (0, h) => format!("{} left", unit(h, "hour")),
        (d, 0) => format!("{} left", unit(d, "day")),
        (d, h) => format!("{} {} left", unit(d, "day"), unit(h, "hour")),
    }
}

/// The time left until a window resets, or why it is not known.
#[must_use]
pub fn reset_description(window: &UsageWindow, now_unix: i64) -> String {
    match window.resets_at {
        Some(time) if time > now_unix => time_left(time, now_unix),
        Some(_) => "Reset due".to_owned(),
        None => "Reset unknown".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_left_counts_days_and_hours() {
        let now = 1_766_448_000_i64; // 2026-12-16T00:00:00Z
        assert_eq!(
            time_left(now + 2 * 86_400 + 5 * 3600 + 1800, now),
            "2 days 5 hours left"
        );
        assert_eq!(time_left(now + 86_400 + 3600, now), "1 day 1 hour left");
        assert_eq!(time_left(now + 3 * 86_400, now), "3 days left");
        assert_eq!(time_left(now + 4 * 3600 + 59 * 60, now), "4 hours left");
        assert_eq!(time_left(now + 1200, now), "Less than an hour left");
        assert_eq!(time_left(now - 86_400, now), "Less than an hour left");
    }

    #[test]
    fn quota_levels_split_remaining_in_thirds() {
        assert_eq!(QuotaLevel::of(0), QuotaLevel::Critical);
        assert_eq!(QuotaLevel::of(33), QuotaLevel::Critical);
        assert_eq!(QuotaLevel::of(34), QuotaLevel::Low);
        assert_eq!(QuotaLevel::of(66), QuotaLevel::Low);
        assert_eq!(QuotaLevel::of(67), QuotaLevel::Good);
        assert_eq!(QuotaLevel::of(100), QuotaLevel::Good);
    }

    #[test]
    fn window_names_expand_known_labels() {
        assert_eq!(window_name(Provider::Cursor, "Plan").name, "Total usage");
        assert_eq!(
            window_name(Provider::Antigravity, "5h").group,
            Some("Gemini models")
        );
    }
}
