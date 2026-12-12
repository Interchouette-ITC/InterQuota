//! Local provider protocols. Each reader owns only its credential shape and usage mapping.

mod antigravity;
mod claude;
mod codex;
mod cursor;
mod grok;
mod kimi;
mod kiro;
mod opencode_go;

use serde_json::Value;

use crate::model::{Provider, UsageWindow};
use crate::ports::{HttpRequest, Method, ReadError, ReaderContext, ReaderFuture};

#[derive(Debug)]
pub struct ProviderUsage {
    pub label: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub note: Option<String>,
}

impl ProviderUsage {
    #[must_use]
    pub const fn new(label: Option<String>, windows: Vec<UsageWindow>) -> Self {
        Self {
            label,
            windows,
            note: None,
        }
    }
}

pub trait LocalProvider: Send + Sync {
    fn provider(&self) -> Provider;
    fn read<'a>(
        &'a self,
        context: &'a ReaderContext<'a>,
    ) -> ReaderFuture<'a, Result<ProviderUsage, ReadError>>;
}

static ANTIGRAVITY: antigravity::Reader = antigravity::Reader;
static CLAUDE: claude::Reader = claude::Reader;
static CODEX: codex::Reader = codex::Reader;
static CURSOR: cursor::Reader = cursor::Reader;
static GROK: grok::Reader = grok::Reader;
static KIMI: kimi::Reader = kimi::Reader;
static KIRO: kiro::Reader = kiro::Reader;
static OPENCODE_GO: opencode_go::Reader = opencode_go::Reader;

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
    if let Some(raw) = value.as_i64() {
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
    use base64::Engine;
    let body = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(body)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}
