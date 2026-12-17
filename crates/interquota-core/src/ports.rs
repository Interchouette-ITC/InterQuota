//! Ports that provider readers and the usage service depend on.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use serde_json::Value;

use crate::model::{AccountStatus, Provider};

/// Boxed async result used by HTTP and usage futures.
pub type ReaderFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// HTTP method for outbound provider calls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Method {
    /// HTTP GET.
    Get,
    /// HTTP POST.
    Post,
}

/// Outbound HTTP request built by provider readers.
pub struct HttpRequest {
    /// HTTP method.
    pub method: Method,
    /// Absolute request URL.
    pub url: String,
    /// Extra headers as name/value pairs.
    pub headers: Vec<(&'static str, String)>,
    /// Optional JSON body.
    pub json: Option<Value>,
    /// Optional form body.
    pub form: Option<Vec<(&'static str, String)>>,
}

/// HTTP response returned to provider readers.
pub struct HttpResponse {
    /// Status code.
    pub status: u16,
    /// Parsed JSON body.
    ///
    /// Successful responses with an empty or non-JSON body return
    /// [`crate::model::AccountStatus::InvalidData`] from the adapter instead of
    /// a response. Unsuccessful responses with an empty or non-JSON body set
    /// this to [`serde_json::Value::Null`]. Bodies are not normalized to `{}`.
    pub json: Value,
    /// True when the response is an auth challenge.
    pub challenge: bool,
}

/// Failure while reading local credentials or remote usage.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{message}")]
pub struct ReadError {
    /// Account status that should be recorded for this failure.
    pub status: AccountStatus,
    /// Short static message suitable for UI and robot errors.
    pub message: &'static str,
}

impl ReadError {
    /// Builds a read error with the status that should be persisted.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::model::AccountStatus;
    /// use interquota_core::ports::ReadError;
    /// let error = ReadError::new(AccountStatus::Missing, "local credentials are absent");
    /// assert_eq!(error.status, AccountStatus::Missing);
    /// ```
    #[must_use]
    pub const fn new(status: AccountStatus, message: &'static str) -> Self {
        Self { status, message }
    }
}

/// A cookie row from a Chromium-based app's cookie database.
#[derive(Clone, Default, Eq, PartialEq)]
pub struct ChromiumCookie {
    /// The `host_key` column, such as `.claude.ai`.
    pub host: String,
    /// The plaintext value, used when `encrypted` is empty.
    pub value: String,
    /// The encrypted value with its `v10` or `v11` prefix.
    pub encrypted: Vec<u8>,
    /// The database schema version; version 24 and later prefix values with a host digest.
    pub schema: i64,
}

impl std::fmt::Debug for ChromiumCookie {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChromiumCookie")
            .field("host", &self.host)
            .field("value", &"[redacted]")
            .field("encrypted_len", &self.encrypted.len())
            .field("schema", &self.schema)
            .finish()
    }
}

/// Filesystem and local-database access for provider readers.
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

    /// Reads the `OpenCode` console sign-ins stored in `OpenCode`'s database.
    ///
    /// # Errors
    /// Returns an error when the database exists and cannot be queried.
    fn read_opencode_credentials(&self, _path: &Path) -> Result<Vec<Value>, ReadError> {
        Ok(Vec::new())
    }

    /// Reads one cookie from a Chromium-based app's read-only cookie database.
    ///
    /// # Errors
    /// Returns an error when the cookie database exists and cannot be queried.
    fn read_chromium_cookie(
        &self,
        _path: &Path,
        _hosts: &[&str],
        _name: &str,
    ) -> Result<Option<ChromiumCookie>, ReadError> {
        Ok(None)
    }
}

/// Blocking-style HTTP client used inside async provider futures.
pub trait HttpClient: Send + Sync {
    /// Sends one request and returns status plus JSON.
    fn send(&self, request: HttpRequest) -> ReaderFuture<'_, Result<HttpResponse, ReadError>>;
}

/// Clock used for observation timestamps and expiry checks.
pub trait Clock: Send + Sync {
    /// Current Unix time in seconds.
    fn unix_seconds(&self) -> i64;
}

/// InterQuota-owned credential storage (connect flows).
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

/// Lookups into provider-owned OS credential stores and cookie vaults.
pub trait ExternalSecrets: Send + Sync {
    /// # Errors
    /// Returns an error when a provider-owned keyring entry cannot be read.
    fn lookup(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, ReadError>;

    /// Reads the password a Chromium-based app keeps for encrypting its cookies.
    ///
    /// # Errors
    /// Returns an error when the platform keyring cannot be read.
    fn safe_storage_password(&self, _application: &str) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(None)
    }

    /// Decrypts data protected for the current Windows user.
    ///
    /// # Errors
    /// Returns an error when the platform refuses to decrypt the data.
    fn unprotect(&self, _data: &[u8]) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(None)
    }
}

/// Resolved filesystem roots for local provider discovery.
#[derive(Clone, Debug)]
pub struct Locations {
    /// User home directory.
    pub home: PathBuf,
    /// XDG-style config root (`~/.config` by default).
    pub config: PathBuf,
    /// XDG-style data root (`~/.local/share` by default).
    pub data: PathBuf,
    /// Codex home (`~/.codex` by default).
    pub codex: PathBuf,
    /// Grok home (`~/.grok` by default).
    pub grok: PathBuf,
    /// Kimi home (`~/.kimi-code` by default).
    pub kimi: PathBuf,
    /// Vibe home (`~/.vibe` by default).
    pub vibe: PathBuf,
}

impl Locations {
    /// Builds default provider locations under `home`.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::path::PathBuf;
    /// use interquota_core::ports::Locations;
    /// let locations = Locations::from_home(PathBuf::from("/tmp/home"));
    /// assert_eq!(locations.codex, PathBuf::from("/tmp/home/.codex"));
    /// assert_eq!(locations.vibe, PathBuf::from("/tmp/home/.vibe"));
    /// ```
    #[must_use]
    pub fn from_home(home: PathBuf) -> Self {
        Self {
            config: home.join(".config"),
            data: home.join(".local/share"),
            codex: home.join(".codex"),
            grok: home.join(".grok"),
            kimi: home.join(".kimi-code"),
            vibe: home.join(".vibe"),
            home,
        }
    }
}

/// Shared dependencies passed into local provider readers.
pub struct ReaderContext<'a> {
    /// Local file and database access.
    pub files: &'a dyn FileAccess,
    /// Outbound HTTP client.
    pub http: &'a dyn HttpClient,
    /// Clock for observation timestamps.
    pub clock: &'a dyn Clock,
    /// Provider-owned OS secrets and cookie vaults.
    pub external: &'a dyn ExternalSecrets,
    /// Resolved filesystem roots.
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Bare;

    impl FileAccess for Bare {
        fn read(&self, _path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
            Ok(None)
        }

        fn list(&self, _path: &Path) -> Result<Vec<PathBuf>, ReadError> {
            Ok(Vec::new())
        }

        fn read_kiro_token(&self, _path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
            Ok(Some(b"token".to_vec()))
        }
    }

    impl ExternalSecrets for Bare {
        fn lookup(&self, _service: &str, _account: &str) -> Result<Option<Vec<u8>>, ReadError> {
            Ok(None)
        }
    }

    #[test]
    fn optional_sources_default_to_nothing() {
        let path = Path::new("missing");
        assert!(Bare.read(path).unwrap().is_none());
        assert_eq!(Bare.list(path).unwrap(), Vec::<PathBuf>::new());
        assert!(Bare.lookup("service", "account").unwrap().is_none());
        assert_eq!(Bare.read_kiro_tokens(path).unwrap(), [b"token".to_vec()]);
        assert!(Bare.read_cursor_auth(path).unwrap().is_none());
        assert_eq!(
            Bare.read_opencode_credentials(path).unwrap(),
            Vec::<Value>::new()
        );
        assert!(
            Bare.read_chromium_cookie(path, &["example.invalid"], "session")
                .unwrap()
                .is_none()
        );
        assert!(Bare.safe_storage_password("App").unwrap().is_none());
        assert!(Bare.unprotect(b"data").unwrap().is_none());
    }
}
