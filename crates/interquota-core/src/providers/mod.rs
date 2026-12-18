//! Local provider protocols. Each reader owns only its credential shape and usage mapping.

pub(crate) mod antigravity;
mod chromium;
pub(crate) mod claude;
pub(crate) mod codex;
pub(crate) mod cursor;
pub(crate) mod grok;
mod kimi;
pub(crate) mod kiro;
mod mistral;
pub(crate) mod opencode_go;

use base64::Engine as _;
use num_traits::ToPrimitive;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::model::{Provider, UsageWindow};
use crate::ports::{HttpRequest, Method, ReadError, ReaderContext, ReaderFuture};

/// A provider usage response before it has been associated with a saved account.
#[derive(Debug)]
pub struct ProviderUsage {
    /// Optional display label from the provider source.
    pub label: Option<String>,
    /// Subscription plan reported by the provider, independent of the label.
    pub plan: Option<String>,
    /// Observed usage windows for this session.
    pub windows: Vec<UsageWindow>,
    /// Optional operator-facing note (not persisted as a window).
    pub note: Option<String>,
}

impl ProviderUsage {
    /// Builds usage with no note.
    #[must_use]
    pub const fn new(label: Option<String>, windows: Vec<UsageWindow>) -> Self {
        Self {
            label,
            plan: None,
            windows,
            note: None,
        }
    }

    /// Attaches a provider-reported subscription plan.
    #[must_use]
    pub fn with_plan(mut self, plan: Option<String>) -> Self {
        self.plan = plan;
        self
    }
}

/// A provider that can discover and read local sign-ins.
pub trait LocalProvider: Send + Sync {
    /// Returns the provider that owns these local sessions.
    fn provider(&self) -> Provider;
    /// Reads the primary local session, preserving the provider's source order.
    fn read<'a>(
        &'a self,
        context: &'a ReaderContext<'a>,
    ) -> ReaderFuture<'a, Result<ProviderUsage, ReadError>> {
        Box::pin(async move {
            let session = self
                .scan(context)?
                .into_iter()
                .next()
                .ok_or(ReadError::new(
                    crate::AccountStatus::Missing,
                    "No local sign-in found",
                ))??;
            session.usage.await
        })
    }

    /// Discovers local sessions and prepares each usage request independently.
    ///
    /// # Errors
    /// Returns a discovery error if the local source cannot be opened.
    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError>;
}

/// Local sessions in provider preference order, with errors for individual entries.
pub type LocalSessions<'a> = Vec<Result<LocalSession<'a>, ReadError>>;

/// The identity available before the provider's usage endpoint is called.
pub struct LocalSession<'a> {
    /// Stable account identifier within this provider.
    pub id: String,
    /// Readable account or source label safe to show in Providers.
    pub label: String,
    /// Usage observation deferred until the session is selected for import or refresh.
    pub usage: ReaderFuture<'a, Result<ProviderUsage, ReadError>>,
}

impl<'a> LocalSession<'a> {
    pub(super) fn new(
        id: String,
        label: impl Into<String>,
        usage: impl std::future::Future<Output = Result<ProviderUsage, ReadError>> + Send + 'a,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            usage: Box::pin(usage),
        }
    }
}

pub(crate) fn short_scope(scope: &str) -> String {
    let count = scope.chars().count();
    let tail: String = scope.chars().skip(count.saturating_sub(8)).collect();
    if count > 8 {
        format!("…{tail}")
    } else {
        tail
    }
}

pub(crate) fn account_id(parts: &[&str]) -> String {
    format!("account:{}", identity_hash(parts))
}

pub(crate) fn identity_hash(parts: &[&str]) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update(part.len().to_string().as_bytes());
        digest.update(b":");
        digest.update(part.as_bytes());
    }
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest.finalize())
}

static ANTIGRAVITY: antigravity::Reader = antigravity::Reader;
static CLAUDE: claude::Reader = claude::Reader;
static CODEX: codex::Reader = codex::Reader;
static CURSOR: cursor::Reader = cursor::Reader;
static GROK: grok::Reader = grok::Reader;
static KIMI: kimi::Reader = kimi::Reader;
static KIRO: kiro::Reader = kiro::Reader;
static MISTRAL: mistral::Reader = mistral::Reader;
static OPENCODE_GO: opencode_go::Reader = opencode_go::Reader;

/// Returns the local credential reader for `provider`, when one exists.
///
/// [`Provider::GithubCopilot`] has no local reader and returns `None`.
///
/// # Examples
///
/// ```
/// use interquota_core::{Provider, providers::local_reader};
/// assert!(local_reader(Provider::Claude).is_some());
/// assert!(local_reader(Provider::GithubCopilot).is_none());
/// ```
#[must_use]
pub fn local_reader(provider: Provider) -> Option<&'static dyn LocalProvider> {
    match provider {
        Provider::GithubCopilot => None,
        Provider::Antigravity => Some(&ANTIGRAVITY),
        Provider::Claude => Some(&CLAUDE),
        Provider::Codex => Some(&CODEX),
        Provider::Cursor => Some(&CURSOR),
        Provider::Grok => Some(&GROK),
        Provider::Kimi => Some(&KIMI),
        Provider::Kiro => Some(&KIRO),
        Provider::Mistral => Some(&MISTRAL),
        Provider::OpencodeGo => Some(&OPENCODE_GO),
    }
}

pub(super) fn get_request(url: &str, headers: Vec<(&'static str, String)>) -> HttpRequest {
    HttpRequest {
        method: Method::Get,
        url: url.to_owned(),
        headers,
        json: None,
        form: None,
    }
}

pub(super) fn bearer(token: &str) -> (&'static str, String) {
    ("authorization", format!("Bearer {token}"))
}

pub(super) fn text(root: &Value, path: &[&str]) -> Option<String> {
    at(root, path)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(super) fn number(root: &Value, path: &[&str]) -> Option<f64> {
    let value = at(root, path)?;
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .filter(|n: &f64| n.is_finite())
}

pub(super) fn at<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(root, |value, key| value.get(*key))
}

pub(super) fn first_text(root: &Value, paths: &[&[&str]]) -> Option<String> {
    paths.iter().find_map(|path| text(root, path))
}

pub(super) fn first_number(root: &Value, paths: &[&[&str]]) -> Option<f64> {
    paths.iter().find_map(|path| number(root, path))
}

pub(super) fn timestamp(value: &Value) -> Option<i64> {
    if let Some(raw) = value
        .as_i64()
        .or_else(|| value.as_f64().and_then(|raw| raw.to_i64()))
    {
        return Some(if raw > 10_000_000_000 {
            raw / 1000
        } else {
            raw
        });
    }
    let raw = value.as_str()?.trim();
    if let Ok(number) = raw.parse::<i64>() {
        return Some(if number > 10_000_000_000 {
            number / 1000
        } else {
            number
        });
    }
    raw.parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_second)
}

pub(super) fn time_at(root: &Value, path: &[&str]) -> Option<i64> {
    at(root, path).and_then(timestamp)
}

pub(super) fn jwt_claims(token: &str) -> Option<Value> {
    let body = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(body)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}
