//! Shared process helpers for opening storage and provider contexts.

use interquota_core::Provider;
use interquota_core::adapters::{OsFiles, OsSecrets, ReqwestHttp, SystemClock, system_locations};
use interquota_core::paths;
use interquota_core::ports::{HttpClient, Locations, ReaderContext};
use interquota_core::store::SqliteStore;

use crate::error::CliError;

/// Opens the account database, creating parent directories as needed.
///
/// Path resolution uses [`paths::database_path`] (`INTERQUOTA_DATABASE` or
/// `INTERQUOTA_HOME` / platform default).
///
/// # Errors
/// Returns [`CliError`] with exit [`crate::exit::Code::Config`] when the path
/// cannot be resolved, or [`crate::exit::Code::General`] when SQLite open fails.
pub fn open_store() -> Result<SqliteStore, CliError> {
    let path = paths::database_path().map_err(|error| {
        CliError::config("database_path", error.to_string())
            .suggest("Set INTERQUOTA_HOME or INTERQUOTA_DATABASE.")
    })?;
    SqliteStore::open(&path).map_err(|error| {
        CliError::general(
            "database_open",
            format!("Could not open the account database: {error}"),
        )
        .suggest("Run `interquota doctor` for local diagnostics.")
    })
}

/// Parses a required provider slug into a [`Provider`].
///
/// # Errors
/// Returns a configuration error (`unknown_provider`) when the slug is unknown.
pub fn parse_provider(slug: &str) -> Result<Provider, CliError> {
    Provider::from_slug(slug).ok_or_else(|| {
        CliError::config("unknown_provider", format!("Unknown provider `{slug}`"))
            .suggest("Run `interquota providers list` for valid slugs.")
    })
}

/// Builds the OS reader context used by import, detect, refresh, and connect.
pub struct OsContext {
    /// HTTP client.
    pub http: ReqwestHttp,
    /// Filesystem access.
    pub files: OsFiles,
    /// Clock.
    pub clock: SystemClock,
    /// Platform locations.
    pub locations: Locations,
    /// External secret readers.
    pub external: interquota_core::adapters::OsExternalSecrets,
}

impl OsContext {
    /// Creates OS adapters for local readers.
    ///
    /// # Errors
    /// Returns an error when HTTP or locations cannot be initialized.
    pub fn new() -> Result<Self, CliError> {
        let http = ReqwestHttp::new().map_err(|error| {
            CliError::general("http", format!("Could not create the HTTP client: {error}"))
        })?;
        let locations = system_locations().ok_or_else(|| {
            CliError::config("locations", "Could not resolve platform locations")
                .suggest("Set HOME or the platform data directories.")
        })?;
        Ok(Self {
            http,
            files: OsFiles,
            clock: SystemClock,
            locations,
            external: interquota_core::adapters::OsExternalSecrets,
        })
    }

    /// Borrows a [`ReaderContext`] for provider readers.
    #[must_use]
    pub fn reader(&self) -> ReaderContext<'_> {
        ReaderContext {
            files: &self.files,
            http: &self.http as &dyn HttpClient,
            clock: &self.clock,
            locations: &self.locations,
            external: &self.external,
        }
    }
}

/// Shared secret store handle.
#[must_use]
pub const fn secrets() -> OsSecrets {
    OsSecrets
}
