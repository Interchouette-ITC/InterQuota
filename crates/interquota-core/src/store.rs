//! SQLite-backed account and reading storage.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::model::{Account, Provider, Reading};

const SCHEMA: i64 = 3;
const HISTORY_LIMIT: i64 = 1000;

/// Persistence failures for account and reading storage.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Underlying SQLite operation failed.
    #[error("database operation failed")]
    Database(#[from] rusqlite::Error),
    /// Stored JSON metadata or reading payload could not be decoded.
    #[error("stored account data is invalid")]
    Data(#[from] serde_json::Error),
    /// On-disk schema version is newer than this binary supports.
    #[error("database schema {0} is newer than supported")]
    NewerSchema(i64),
    /// A reading's provider/account ids do not match the account being saved.
    #[error("reading account does not match the account record")]
    MismatchedReading,
}

/// Account list and usage history persistence.
pub trait Repository {
    /// Upserts an account and optionally stores a reading.
    ///
    /// Implementations may replace a reading that shares the same account and
    /// observation timestamp, and may retain only a bounded newest window of
    /// history (SQLite keeps the newest 1000 per account).
    ///
    /// # Errors
    /// Returns an error if the record cannot be stored or the reading mismatches
    /// the account.
    fn save(&mut self, account: &Account, reading: Option<&Reading>) -> Result<(), StoreError>;
    /// Returns every enabled account currently in the store.
    ///
    /// # Errors
    /// Returns an error if stored account data cannot be read.
    fn accounts(&self) -> Result<Vec<Account>, StoreError>;
    /// Returns newest-first readings for one account, capped by `limit`.
    ///
    /// # Errors
    /// Returns an error if stored readings cannot be read.
    fn history(
        &self,
        provider: Provider,
        account: &str,
        limit: u32,
    ) -> Result<Vec<Reading>, StoreError>;
}

/// SQLite implementation of [`crate::store::Repository`].
pub struct SqliteStore {
    connection: Connection,
}

impl SqliteStore {
    /// Opens (or creates) the database at `path` and runs migrations.
    ///
    /// # Errors
    /// Returns an error if the database cannot be opened or migrated.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let store = Self::new(Connection::open(path)?)?;
        let _ = crate::paths::restrict_database_file(path);
        Ok(store)
    }

    /// Opens an empty in-memory database (tests and ephemeral callers).
    ///
    /// # Errors
    /// Returns an error if an in-memory database cannot be initialized.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::store::{Repository, SqliteStore};
    /// let store = SqliteStore::memory().expect("in-memory store");
    /// assert!(store.accounts().unwrap().is_empty());
    /// ```
    pub fn memory() -> Result<Self, StoreError> {
        Self::new(Connection::open_in_memory()?)
    }

    fn new(mut connection: Connection) -> Result<Self, StoreError> {
        connection.execute_batch("PRAGMA foreign_keys=ON")?;
        let migration =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: i64 = migration.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA {
            return Err(StoreError::NewerSchema(version));
        }
        if version == 0 {
            migration.execute_batch(
                "CREATE TABLE accounts (
                    provider TEXT NOT NULL, account_id TEXT NOT NULL, metadata TEXT NOT NULL,
                    PRIMARY KEY(provider, account_id)
                );
                CREATE TABLE readings (
                    provider TEXT NOT NULL, account_id TEXT NOT NULL, observed_at INTEGER NOT NULL,
                    data TEXT NOT NULL,
                    PRIMARY KEY(provider, account_id, observed_at),
                    FOREIGN KEY(provider, account_id) REFERENCES accounts(provider, account_id) ON DELETE CASCADE
                );
                CREATE INDEX readings_newest ON readings(provider, account_id, observed_at DESC);
                PRAGMA user_version=1;"
            )?;
        }
        if version < 2 {
            migration.execute_batch(
                "ALTER TABLE accounts ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1;
                 UPDATE accounts AS account SET enabled=0
                 WHERE account_id='local:' || provider AND NOT EXISTS (
                     SELECT 1 FROM readings
                     WHERE provider=account.provider AND account_id=account.account_id
                 );
                 PRAGMA user_version=2;",
            )?;
        }
        if version < 3 {
            migrate_local_ids(&migration)?;
            migration.execute_batch("PRAGMA user_version=3;")?;
        }
        migration.commit()?;
        Ok(Self { connection })
    }

    /// Marks just this account inactive so its readings remain available.
    ///
    /// # Errors
    /// Returns a database error if the account cannot be updated.
    pub fn disable_account(&mut self, provider: Provider, account: &str) -> Result<(), StoreError> {
        self.connection.execute(
            "UPDATE accounts SET enabled=0 WHERE provider=?1 AND account_id=?2",
            params![provider.slug(), account],
        )?;
        Ok(())
    }

    /// Returns the newest reading for `account`, if any.
    ///
    /// # Errors
    /// Returns an error if the latest stored reading cannot be decoded.
    pub fn latest(&self, provider: Provider, account: &str) -> Result<Option<Reading>, StoreError> {
        let data = self.connection.query_row(
            "SELECT data FROM readings WHERE provider=?1 AND account_id=?2 ORDER BY observed_at DESC LIMIT 1",
            params![provider.slug(), account], |row| row.get::<_, String>(0),
        ).optional()?;
        data.map(|data| serde_json::from_str(&data).map_err(StoreError::from))
            .transpose()
    }
}

/// Early multi-account imports prefixed the same SHA-256 digest with `local:`.
/// Preserve the canonical row's credentials, enabled flag and readings on conflicts.
/// Provider-wide slots such as `local:codex` have no digest and stay separate.
fn migrate_local_ids(db: &Connection) -> Result<(), StoreError> {
    let mut statement = db.prepare(
        "SELECT provider, account_id FROM accounts
         WHERE account_id GLOB 'local:*' AND length(account_id)=49
         AND substr(account_id,7) NOT GLOB '*[^A-Za-z0-9_-]*'
         AND json_extract(metadata,'$.source')='local'",
    )?;
    let aliases = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (provider, old) in aliases {
        let id = old.replacen("local:", "account:", 1);
        db.execute(
            "INSERT INTO accounts(provider,account_id,metadata,enabled)
             SELECT provider,?3,json_set(metadata,'$.id',?3),enabled FROM accounts
             WHERE provider=?1 AND account_id=?2
             ON CONFLICT(provider,account_id) DO NOTHING",
            params![provider, old, id],
        )?;
        db.execute(
            "INSERT INTO readings(provider,account_id,observed_at,data)
             SELECT provider,?3,observed_at,json_set(data,'$.account_id',?3) FROM readings
             WHERE provider=?1 AND account_id=?2
             ON CONFLICT(provider,account_id,observed_at) DO NOTHING",
            params![provider, old, id],
        )?;
        db.execute(
            "DELETE FROM readings WHERE provider=?1 AND account_id=?2",
            params![provider, old],
        )?;
        db.execute(
            "DELETE FROM accounts WHERE provider=?1 AND account_id=?2",
            params![provider, old],
        )?;
    }
    Ok(())
}

impl Repository for SqliteStore {
    fn save(&mut self, account: &Account, reading: Option<&Reading>) -> Result<(), StoreError> {
        if reading.is_some_and(|item| {
            let provider_differs = item.provider != account.provider;
            let account_differs = item.account_id != account.id;
            provider_differs || account_differs
        }) {
            return Err(StoreError::MismatchedReading);
        }

        let transaction = self.connection.transaction()?;
        transaction.execute(
            "INSERT INTO accounts(provider,account_id,metadata) VALUES (?1,?2,?3)
             ON CONFLICT(provider,account_id) DO UPDATE SET metadata=excluded.metadata,enabled=1",
            params![
                account.provider.slug(),
                account.id,
                serde_json::to_string(account)?
            ],
        )?;
        if let Some(item) = reading {
            transaction.execute(
                "INSERT INTO readings(provider,account_id,observed_at,data) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(provider,account_id,observed_at) DO UPDATE SET data=excluded.data",
                params![
                    item.provider.slug(),
                    item.account_id,
                    item.observed_at,
                    serde_json::to_string(item)?
                ],
            )?;
            transaction.execute(
                "DELETE FROM readings WHERE provider=?1 AND account_id=?2 AND observed_at NOT IN
                 (SELECT observed_at FROM readings WHERE provider=?1 AND account_id=?2 ORDER BY observed_at DESC LIMIT ?3)",
                params![item.provider.slug(), item.account_id, HISTORY_LIMIT],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn accounts(&self) -> Result<Vec<Account>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT metadata FROM accounts WHERE enabled=1 ORDER BY provider, account_id",
        )?;
        let records = statement.query_map([], |row| row.get::<_, String>(0))?;
        records
            .map(|record| Ok(serde_json::from_str(&record?)?))
            .collect()
    }

    fn history(
        &self,
        provider: Provider,
        account: &str,
        limit: u32,
    ) -> Result<Vec<Reading>, StoreError> {
        let mut statement = self.connection.prepare(
            "SELECT data FROM readings WHERE provider=?1 AND account_id=?2 ORDER BY observed_at DESC LIMIT ?3"
        )?;
        let records = statement.query_map(
            params![provider.slug(), account, i64::from(limit.min(1000))],
            |row| row.get::<_, String>(0),
        )?;
        records
            .map(|record| Ok(serde_json::from_str(&record?)?))
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/support/store.rs"]
mod tests;
