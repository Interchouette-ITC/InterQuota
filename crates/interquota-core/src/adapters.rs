use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

use crate::model::{AccountStatus, Provider};
use crate::ports::{
    Clock, ExternalSecrets, FileAccess, HttpClient, HttpRequest, HttpResponse, Locations, Method,
    ReadError, ReaderFuture, SecretStore,
};

const MAX_FILE_BYTES: u64 = 1024 * 1024;

pub struct OsFiles;

impl FileAccess for OsFiles {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => {
                return Err(ReadError::new(
                    AccountStatus::Unavailable,
                    "local file cannot be opened",
                ));
            }
        };
        let length = file_length(file.metadata())?;
        if length > MAX_FILE_BYTES {
            return Err(ReadError::new(
                AccountStatus::InvalidData,
                "local file exceeds the size limit",
            ));
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ReadError::new(AccountStatus::Unavailable, "local file cannot be read"))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(ReadError::new(
                AccountStatus::InvalidData,
                "local file exceeds the size limit",
            ));
        }
        Ok(Some(bytes))
    }

    fn list(&self, path: &Path) -> Result<Vec<PathBuf>, ReadError> {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => {
                return Err(ReadError::new(
                    AccountStatus::Unavailable,
                    "local directory cannot be listed",
                ));
            }
        };
        collect_file_paths(entries)
    }

    fn read_kiro_token(&self, path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(self.read_kiro_tokens(path)?.into_iter().next())
    }

    fn read_kiro_tokens(&self, path: &Path) -> Result<Vec<Vec<u8>>, ReadError> {
        let Some(db) = open_read_only(path)? else {
            return Ok(Vec::new());
        };
        let mut statement = db
            .prepare("SELECT value FROM auth_kv WHERE key LIKE 'kirocli:%:token' ORDER BY key")
            .map_err(|_| kiro_db_error())?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|_| kiro_db_error())?;
        rows.map(|row| row.map(String::into_bytes).map_err(|_| kiro_db_error()))
            .collect()
    }

    fn read_cursor_auth(&self, path: &Path) -> Result<Option<serde_json::Value>, ReadError> {
        let Some(db) = open_read_only(path)? else {
            return Ok(None);
        };
        let error = || {
            ReadError::new(
                AccountStatus::InvalidData,
                "Cursor IDE state cannot be read",
            )
        };
        let mut statement = db.prepare(
            "SELECT key,value FROM ItemTable WHERE key IN ('cursorAuth/accessToken','cursorAuth/cachedEmail')"
        ).map_err(|_| error())?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| error())?;
        let mut auth = serde_json::Map::new();
        for row in rows {
            let (key, value) = row.map_err(|_| error())?;
            let key = if key == "cursorAuth/accessToken" {
                "accessToken"
            } else {
                "email"
            };
            auth.insert(key.to_owned(), serde_json::Value::String(value));
        }
        Ok(auth
            .contains_key("accessToken")
            .then_some(serde_json::Value::Object(auth)))
    }
}

fn open_read_only(path: &Path) -> Result<Option<Connection>, ReadError> {
    if !path.try_exists().map_err(|_| {
        ReadError::new(
            AccountStatus::Unavailable,
            "Local database cannot be inspected",
        )
    })? {
        return Ok(None);
    }
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map(Some)
        .map_err(|_| {
            ReadError::new(
                AccountStatus::Unavailable,
                "Local database cannot be opened",
            )
        })
}

const fn kiro_db_error() -> ReadError {
    ReadError::new(
        AccountStatus::InvalidData,
        "Kiro database has no readable token",
    )
}

fn file_length(metadata: std::io::Result<fs::Metadata>) -> Result<u64, ReadError> {
    metadata.map(|value| value.len()).map_err(|_| {
        ReadError::new(
            AccountStatus::Unavailable,
            "local file metadata is unavailable",
        )
    })
}

fn collect_file_paths(
    entries: impl Iterator<Item = std::io::Result<fs::DirEntry>>,
) -> Result<Vec<PathBuf>, ReadError> {
    entries
        .map(|entry| {
            entry.map(|entry| entry.path()).map_err(|_| {
                ReadError::new(
                    AccountStatus::Unavailable,
                    "local directory entry cannot be read",
                )
            })
        })
        .collect()
}

pub struct ReqwestHttp {
    client: reqwest::Client,
}

impl ReqwestHttp {
    /// # Errors
    /// Returns an error when the HTTP client cannot be constructed.
    pub fn new() -> Result<Self, ReadError> {
        Self::with_builder(
            reqwest::Client::builder()
                .timeout(Duration::from_secs(12))
                .redirect(reqwest::redirect::Policy::none()),
        )
    }

    fn with_builder(builder: reqwest::ClientBuilder) -> Result<Self, ReadError> {
        let client = builder
            .build()
            .map_err(|_| ReadError::new(AccountStatus::Unavailable, "HTTP client cannot start"))?;
        Ok(Self { client })
    }
}

impl HttpClient for ReqwestHttp {
    fn send(&self, request: HttpRequest) -> ReaderFuture<'_, Result<HttpResponse, ReadError>> {
        Box::pin(async move {
            let mut builder = match request.method {
                Method::Get => self.client.get(&request.url),
                Method::Post => self.client.post(&request.url),
            };
            for (name, value) in request.headers {
                builder = builder.header(name, value);
            }
            if let Some(body) = request.json {
                builder = builder.json(&body);
            }
            if let Some(fields) = request.form {
                builder = builder.form(&fields);
            }
            let response = builder.send().await.map_err(|_| {
                ReadError::new(
                    AccountStatus::Unavailable,
                    "provider request could not be sent",
                )
            })?;
            let status = response.status().as_u16();
            let challenge = response.headers().contains_key("cf-mitigated");
            if response
                .content_length()
                .is_some_and(|size| size > MAX_FILE_BYTES)
            {
                return Err(ReadError::new(
                    AccountStatus::InvalidData,
                    "provider response exceeds the size limit",
                ));
            }
            let bytes = response.bytes().await.map_err(|_| {
                ReadError::new(
                    AccountStatus::Unavailable,
                    "provider response could not be read",
                )
            })?;
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(ReadError::new(
                    AccountStatus::InvalidData,
                    "provider response exceeds the size limit",
                ));
            }
            let json = if (200..300).contains(&status) {
                serde_json::from_slice(&bytes).map_err(|_| {
                    ReadError::new(
                        AccountStatus::InvalidData,
                        "provider response is invalid JSON",
                    )
                })?
            } else {
                serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
            };
            Ok(HttpResponse {
                status,
                json,
                challenge,
            })
        })
    }
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn unix_seconds(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| i64::try_from(time.as_secs()).unwrap_or(i64::MAX))
    }
}

pub struct OsSecrets;

pub struct OsExternalSecrets;

impl ExternalSecrets for OsExternalSecrets {
    fn lookup(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, ReadError> {
        #[cfg(target_os = "macos")]
        {
            let mut command = std::process::Command::new("/usr/bin/security");
            command.args(["find-generic-password", "-s", service]);
            if !account.is_empty() {
                command.args(["-a", account]);
            }
            let output = command.arg("-w").output().map_err(|_| {
                ReadError::new(AccountStatus::Unavailable, "Keychain cannot be queried")
            })?;
            return match output.status.code() {
                Some(0) => Ok(Some(output.stdout)),
                Some(44) => Ok(None),
                _ => Err(ReadError::new(
                    AccountStatus::Unavailable,
                    "Keychain entry cannot be read",
                )),
            };
        }
        #[cfg(windows)]
        {
            keyring::Entry::store_status().as_ref().map_err(|_| {
                ReadError::new(
                    AccountStatus::Unavailable,
                    "provider credential store is unavailable",
                )
            })?;
            let target = format!("{service}:{account}");
            let modifiers = std::collections::HashMap::from([("target", target.as_str())]);
            let entry = keyring_core::Entry::new_with_modifiers(service, account, &modifiers)
                .map_err(|_| {
                    ReadError::new(
                        AccountStatus::Unavailable,
                        "provider credential store is unavailable",
                    )
                })?;
            match entry.get_secret() {
                Ok(value) => Ok(Some(value)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(_) => Err(ReadError::new(
                    AccountStatus::Unavailable,
                    "provider credential cannot be read",
                )),
            }
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            outside_runtime(|| lookup_external_secret(service, account, keyring::Entry::new))
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn lookup_external_secret(
    service: &str,
    account: &str,
    create: impl FnOnce(&str, &str) -> keyring::Result<keyring::Entry>,
) -> Result<Option<Vec<u8>>, ReadError> {
    let entry = create(service, account).map_err(|_| {
        ReadError::new(
            AccountStatus::Unavailable,
            "provider credential store is unavailable",
        )
    })?;
    match entry.get_secret() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(ReadError::new(
            AccountStatus::Unavailable,
            "provider credential cannot be read",
        )),
    }
}

impl SecretStore for OsSecrets {
    fn put(&self, provider: Provider, account: &str, secret: &str) -> Result<(), ReadError> {
        outside_runtime(|| put_secret(provider, account, secret, keyring::Entry::new))
    }

    fn get(&self, provider: Provider, account: &str) -> Result<Option<String>, ReadError> {
        outside_runtime(|| get_secret(provider, account, keyring::Entry::new))
    }

    fn delete(&self, provider: Provider, account: &str) -> Result<(), ReadError> {
        outside_runtime(|| delete_secret(provider, account, keyring::Entry::new))
    }
}

/// Runs a blocking keyring call off any Tokio runtime: on Linux the keyring blocks on its own
/// D-Bus runtime, which panics when started from inside another runtime.
fn outside_runtime<T: Send>(call: impl FnOnce() -> T + Send) -> T {
    if tokio::runtime::Handle::try_current().is_err() {
        return call();
    }
    std::thread::scope(|scope| {
        scope
            .spawn(call)
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn put_secret(
    provider: Provider,
    account: &str,
    secret: &str,
    create: impl FnOnce(&str, &str) -> keyring::Result<keyring::Entry>,
) -> Result<(), ReadError> {
    keyring_entry(provider, account, create)?
        .set_password(secret)
        .map_err(|_| {
            ReadError::new(
                AccountStatus::Unavailable,
                "credential store rejected the account",
            )
        })
}

fn get_secret(
    provider: Provider,
    account: &str,
    create: impl FnOnce(&str, &str) -> keyring::Result<keyring::Entry>,
) -> Result<Option<String>, ReadError> {
    match keyring_entry(provider, account, create)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(ReadError::new(
            AccountStatus::Unavailable,
            "credential store cannot read the account",
        )),
    }
}

fn delete_secret(
    provider: Provider,
    account: &str,
    create: impl FnOnce(&str, &str) -> keyring::Result<keyring::Entry>,
) -> Result<(), ReadError> {
    match keyring_entry(provider, account, create)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(ReadError::new(
            AccountStatus::Unavailable,
            "credential store cannot remove the account",
        )),
    }
}

fn keyring_entry(
    provider: Provider,
    account: &str,
    create: impl FnOnce(&str, &str) -> keyring::Result<keyring::Entry>,
) -> Result<keyring::Entry, ReadError> {
    if account.is_empty() || account.len() > 200 {
        return Err(ReadError::new(
            AccountStatus::InvalidData,
            "account ID is invalid",
        ));
    }
    create("interquota", &format!("{}:{account}", provider.slug())).map_err(|_| {
        ReadError::new(
            AccountStatus::Unavailable,
            "credential store cannot create an entry",
        )
    })
}

#[must_use]
pub fn system_locations() -> Option<Locations> {
    let home = dirs::home_dir()?;
    let mut locations = Locations::from_home(home);
    apply_directory_overrides(&mut locations, dirs::config_dir(), dirs::data_dir());
    for (name, slot) in [
        ("CODEX_HOME", &mut locations.codex),
        ("GROK_HOME", &mut locations.grok),
        ("KIMI_CODE_HOME", &mut locations.kimi),
    ] {
        if let Some(path) = std::env::var_os(name).filter(|value| !value.is_empty()) {
            *slot = PathBuf::from(path);
        }
    }
    Some(locations)
}

fn apply_directory_overrides(
    locations: &mut Locations,
    config: Option<PathBuf>,
    data: Option<PathBuf>,
) {
    if let Some(path) = config {
        locations.config = path;
    }
    if let Some(path) = data {
        locations.data = path;
    }
}

#[cfg(test)]
#[path = "../tests/support/adapters.rs"]
mod tests;
