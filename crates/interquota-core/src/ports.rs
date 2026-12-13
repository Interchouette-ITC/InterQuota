use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use serde_json::Value;

use crate::model::{AccountStatus, Provider};

pub type ReaderFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Method {
    Get,
    Post,
}

pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub json: Option<Value>,
    pub form: Option<Vec<(&'static str, String)>>,
}

pub struct HttpResponse {
    pub status: u16,
    pub json: Value,
    pub challenge: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct ReadError {
    pub status: AccountStatus,
    pub message: &'static str,
}

impl ReadError {
    #[must_use]
    pub const fn new(status: AccountStatus, message: &'static str) -> Self {
        Self { status, message }
    }
}

pub trait FileAccess: Send + Sync {
    /// # Errors
    /// Returns an error when the file cannot be safely read.
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, ReadError>;
    /// # Errors
    /// Returns an error when the directory cannot be listed.
    fn list(&self, path: &Path) -> Result<Vec<PathBuf>, ReadError>;
    /// # Errors
    /// Returns an error when Kiro's read-only database cannot be queried.
    fn read_kiro_token(&self, path: &Path) -> Result<Option<Vec<u8>>, ReadError>;
    /// Reads the Kiro sessions available in the CLI database.
    ///
    /// # Errors
    /// Returns an error when the database cannot be queried.
    fn read_kiro_tokens(&self, path: &Path) -> Result<Vec<Vec<u8>>, ReadError> {
        Ok(self.read_kiro_token(path)?.into_iter().collect())
    }

    /// Reads Cursor IDE's sign-in from its read-only state database.
    ///
    /// # Errors
    /// Returns an error when the state database exists and cannot be queried.
    fn read_cursor_auth(&self, _path: &Path) -> Result<Option<Value>, ReadError> {
        Ok(None)
    }
}

pub trait HttpClient: Send + Sync {
    fn send(&self, request: HttpRequest) -> ReaderFuture<'_, Result<HttpResponse, ReadError>>;
}

pub trait Clock: Send + Sync {
    fn unix_seconds(&self) -> i64;
}

pub trait SecretStore: Send + Sync {
    /// # Errors
    /// Returns an error when the secret cannot be stored.
    fn put(&self, provider: Provider, account: &str, secret: &str) -> Result<(), ReadError>;
    /// # Errors
    /// Returns an error when the store cannot be read.
    fn get(&self, provider: Provider, account: &str) -> Result<Option<String>, ReadError>;
    /// # Errors
    /// Returns an error when the secret cannot be removed.
    fn delete(&self, provider: Provider, account: &str) -> Result<(), ReadError>;
}

pub trait ExternalSecrets: Send + Sync {
    /// # Errors
    /// Returns an error when a provider-owned keyring entry cannot be read.
    fn lookup(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, ReadError>;
}

#[derive(Clone, Debug)]
pub struct Locations {
    pub home: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    pub codex: PathBuf,
    pub grok: PathBuf,
    pub kimi: PathBuf,
}

impl Locations {
    #[must_use]
    pub fn from_home(home: PathBuf) -> Self {
        Self {
            config: home.join(".config"),
            data: home.join(".local/share"),
            codex: home.join(".codex"),
            grok: home.join(".grok"),
            kimi: home.join(".kimi-code"),
            home,
        }
    }
}

pub struct ReaderContext<'a> {
    pub files: &'a dyn FileAccess,
    pub http: &'a dyn HttpClient,
    pub clock: &'a dyn Clock,
    pub external: &'a dyn ExternalSecrets,
    pub locations: &'a Locations,
}

pub(crate) fn required_json(files: &dyn FileAccess, path: &Path) -> Result<Value, ReadError> {
    let bytes = files.read(path)?.ok_or(ReadError::new(
        AccountStatus::Missing,
        "local credentials are absent",
    ))?;
    serde_json::from_slice(&bytes).map_err(|_| {
        ReadError::new(
            AccountStatus::InvalidData,
            "local credentials are invalid JSON",
        )
    })
}

pub(crate) fn token(value: Option<&Value>) -> Result<String, ReadError> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or(ReadError::new(
            AccountStatus::InvalidData,
            "local credentials have no access token",
        ))
}

pub(crate) async fn request_json(
    http: &dyn HttpClient,
    request: HttpRequest,
) -> Result<Value, ReadError> {
    let response = http.send(request).await?;
    match response.status {
        200..=299 => Ok(response.json),
        401 => Err(ReadError::new(
            AccountStatus::Unauthorized,
            "provider rejected the local login",
        )),
        403 if response.challenge => Err(ReadError::new(
            AccountStatus::Unavailable,
            "provider challenged the request",
        )),
        403 => Err(ReadError::new(
            AccountStatus::Unauthorized,
            "provider denied access",
        )),
        _ => Err(ReadError::new(
            AccountStatus::Unavailable,
            "provider usage request failed",
        )),
    }
}
