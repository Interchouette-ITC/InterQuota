use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::model::{Account, Provider, Reading};

const SCHEMA: i64 = 1;
const HISTORY_LIMIT: i64 = 1000;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database operation failed")]
    Database(#[from] rusqlite::Error),
    #[error("stored account data is invalid")]
    Data(#[from] serde_json::Error),
    #[error("database schema {0} is newer than supported")]
    NewerSchema(i64),
    #[error("reading account does not match the account record")]
    MismatchedReading,
}

pub trait Repository {
    /// # Errors
    /// Returns an error if the record cannot be stored.
    fn save(&mut self, account: &Account, reading: Option<&Reading>) -> Result<(), StoreError>;
    /// # Errors
    /// Returns an error if stored account data cannot be read.
    fn accounts(&self) -> Result<Vec<Account>, StoreError>;
    /// # Errors
    /// Returns an error if stored readings cannot be read.
    fn history(
        &self,
        provider: Provider,
        account: &str,
        limit: u32,
    ) -> Result<Vec<Reading>, StoreError>;
}

pub struct SqliteStore {
    connection: Connection,
}

impl SqliteStore {
    /// # Errors
    /// Returns an error if the database cannot be opened or migrated.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::new(Connection::open(path)?)
    }

    /// # Errors
    /// Returns an error if an in-memory database cannot be initialized.
    pub fn memory() -> Result<Self, StoreError> {
        Self::new(Connection::open_in_memory()?)
    }

    fn new(mut connection: Connection) -> Result<Self, StoreError> {
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA {
            return Err(StoreError::NewerSchema(version));
        }
        connection.execute_batch("PRAGMA foreign_keys=ON")?;
        if version == 0 {
            let migration = connection.transaction()?;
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
            migration.commit()?;
        }
        Ok(Self { connection })
    }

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
             ON CONFLICT(provider,account_id) DO UPDATE SET metadata=excluded.metadata",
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
        let mut statement = self
            .connection
            .prepare("SELECT metadata FROM accounts ORDER BY provider, account_id")?;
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
