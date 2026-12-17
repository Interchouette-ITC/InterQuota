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
