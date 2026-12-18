//! Domain types for providers, accounts, and quota readings.

use num_traits::ToPrimitive;
use serde::{Deserialize, Serialize};

/// Supported coding-agent providers.
///
/// Slugs are kebab-case strings such as `github-copilot`. Serde uses the same
/// form when these values appear in robot JSON.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    /// GitHub Copilot.
    GithubCopilot,
    /// `OpenAI` Codex agent.
    Codex,
    /// Google Antigravity.
    Antigravity,
    /// Anthropic Claude Code.
    Claude,
    /// Amazon Kiro.
    Kiro,
    /// Cursor IDE.
    Cursor,
    /// xAI Grok.
    Grok,
    /// `OpenCode` Go subscription.
    OpencodeGo,
    /// Moonshot Kimi.
    Kimi,
    /// Mistral Vibe (CLI and Desktop).
    Mistral,
}

impl Provider {
    /// Every known provider, in display-stable order.
    pub const ALL: [Self; 10] = [
        Self::GithubCopilot,
        Self::Codex,
        Self::Antigravity,
        Self::Claude,
        Self::Kiro,
        Self::Cursor,
        Self::Grok,
        Self::OpencodeGo,
        Self::Kimi,
        Self::Mistral,
    ];

    /// Returns the kebab-case slug used in CLI flags, MCP filters, and storage.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::Provider;
    /// assert_eq!(Provider::Codex.slug(), "codex");
    /// ```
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
            Self::Mistral => "mistral",
        }
    }

    /// Returns whether a local filesystem reader exists for this provider.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::Provider;
    /// assert!(Provider::Codex.can_read_local());
    /// assert!(!Provider::GithubCopilot.can_read_local());
    /// ```
    #[must_use]
    pub const fn can_read_local(self) -> bool {
        !matches!(self, Self::GithubCopilot)
    }

    /// Returns whether the connect (OAuth / device) flow is implemented.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::Provider;
    /// assert!(Provider::Claude.can_connect());
    /// assert!(!Provider::Kimi.can_connect());
    /// assert!(!Provider::Mistral.can_connect());
    /// ```
    #[must_use]
    pub const fn can_connect(self) -> bool {
        !matches!(self, Self::Kimi | Self::Mistral)
    }

    /// Parses a provider slug such as `github-copilot`.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::Provider;
    /// assert_eq!(Provider::from_slug("cursor"), Some(Provider::Cursor));
    /// assert_eq!(Provider::from_slug("nope"), None);
    /// ```
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.slug() == slug)
    }

    /// Human-readable provider name for UI and doctor output.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        crate::display::provider_name(self)
    }
}

/// How an account entered the local store.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountSource {
    /// Discovered from local app state without an explicit import action.
    Local,
    /// Added by an import scan.
    Imported,
    /// Added through a connect flow and backed by stored credentials.
    Connected,
}

/// Operational status of a saved account.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    /// Credentials work and usage can be refreshed.
    Ready,
    /// Expected local credentials are absent.
    Missing,
    /// Tokens or sessions are expired.
    Expired,
    /// The provider rejected the credentials.
    Unauthorized,
    /// The provider or local source is temporarily unavailable.
    Unavailable,
    /// Stored credentials or responses cannot be parsed.
    InvalidData,
    /// Present after import before the first successful refresh settles.
    Imported,
}

/// One provider account as stored and shown across CLI, MCP, and UI.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Account {
    /// Provider that owns the account.
    pub provider: Provider,
    /// Stable account id within that provider.
    pub id: String,
    /// Optional display label (email, workspace, fingerprint).
    pub label: Option<String>,
    /// How the account was added.
    pub source: AccountSource,
    /// Latest known operational status.
    pub status: AccountStatus,
    /// Unix seconds of the last metadata update.
    pub updated_at: i64,
    /// Optional short error text when status is not ready.
    pub error: Option<String>,
}

/// One quota window from a provider reading.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    /// Provider-native window label.
    pub label: String,
    /// Remaining quota percent when the provider exposes one.
    pub remaining_percent: Option<u8>,
    /// Absolute reset time as Unix seconds, when known.
    pub resets_at: Option<i64>,
}

impl UsageWindow {
    /// Builds a window from a label, optional remaining percent, and optional reset.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::UsageWindow;
    /// let window = UsageWindow::new("week", Some(40), Some(1_700_000_000));
    /// assert_eq!(window.remaining_percent, Some(40));
    /// ```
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

/// A point-in-time usage observation for one account.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// Provider of the account.
    pub provider: Provider,
    /// Account id the windows belong to.
    pub account_id: String,
    /// Unix seconds when the observation was taken.
    pub observed_at: i64,
    /// Label captured with the reading, when present.
    pub account_label: Option<String>,
    /// Subscription plan reported by the provider, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// Quota windows from the provider response.
    pub windows: Vec<UsageWindow>,
    /// Optional free-form note attached to the reading.
    pub note: Option<String>,
}

/// Converts a used-percent value into remaining percent.
///
/// Returns `None` when `used` is non-finite. Otherwise rounds and clamps to
/// `0..=100`.
///
/// # Examples
///
/// ```
/// use interquota_core::model::remaining_from_used;
/// assert_eq!(remaining_from_used(25.0), Some(75));
/// assert_eq!(remaining_from_used(f64::NAN), None);
/// ```
#[must_use]
pub fn remaining_from_used(used: f64) -> Option<u8> {
    if !used.is_finite() {
        return None;
    }
    bounded_percent(100.0 - used.round())
}

/// Converts a used ratio in `0.0..=1.0` into remaining percent.
///
/// Returns `None` when `used_ratio` is non-finite.
///
/// # Examples
///
/// ```
/// use interquota_core::model::remaining_from_ratio;
/// assert_eq!(remaining_from_ratio(0.25), Some(75));
/// ```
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
