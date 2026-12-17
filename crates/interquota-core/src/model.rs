use num_traits::ToPrimitive;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    GithubCopilot,
    Codex,
    Antigravity,
    Claude,
    Kiro,
    Cursor,
    Grok,
    OpencodeGo,
    Kimi,
}

impl Provider {
    pub const ALL: [Self; 9] = [
        Self::GithubCopilot,
        Self::Codex,
        Self::Antigravity,
        Self::Claude,
        Self::Kiro,
        Self::Cursor,
        Self::Grok,
        Self::OpencodeGo,
        Self::Kimi,
    ];

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::GithubCopilot => "github-copilot",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::Claude => "claude",
            Self::Kiro => "kiro",
            Self::Cursor => "cursor",
            Self::Grok => "grok",
            Self::OpencodeGo => "opencode-go",
            Self::Kimi => "kimi",
        }
    }

    #[must_use]
    pub const fn can_read_local(self) -> bool {
        !matches!(self, Self::GithubCopilot)
    }

    #[must_use]
    pub const fn can_connect(self) -> bool {
        !matches!(self, Self::Kimi)
    }

    /// Parses a provider slug such as `github-copilot`.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.slug() == slug)
    }

    /// Human-readable provider name.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        crate::display::provider_name(self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountSource {
    Local,
    Imported,
    Connected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    Ready,
    Missing,
    Expired,
    Unauthorized,
    Unavailable,
    InvalidData,
    Imported,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub provider: Provider,
    pub id: String,
    pub label: Option<String>,
    pub source: AccountSource,
    pub status: AccountStatus,
    pub updated_at: i64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub label: String,
    pub remaining_percent: Option<u8>,
    pub resets_at: Option<i64>,
}

impl UsageWindow {
    #[must_use]
    pub fn new(
        label: impl Into<String>,
        remaining_percent: Option<u8>,
        resets_at: Option<i64>,
    ) -> Self {
        Self {
            label: label.into(),
            remaining_percent,
            resets_at,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub provider: Provider,
    pub account_id: String,
    pub observed_at: i64,
    pub account_label: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub note: Option<String>,
}

#[must_use]
pub fn remaining_from_used(used: f64) -> Option<u8> {
    if !used.is_finite() {
        return None;
    }
    bounded_percent(100.0 - used.round())
}

#[must_use]
pub fn remaining_from_ratio(used_ratio: f64) -> Option<u8> {
    if !used_ratio.is_finite() {
        return None;
    }
    bounded_percent((1.0 - used_ratio) * 100.0)
}

pub(crate) fn bounded_percent(value: f64) -> Option<u8> {
    value.round().clamp(0.0, 100.0).to_u8()
}
