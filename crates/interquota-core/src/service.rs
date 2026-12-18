//! Import, refresh, connect, and disconnect flows over a [`crate::store::Repository`].

use crate::connection::{self, ConnectedAccount, ConnectionError};
use crate::model::{Account, AccountSource, AccountStatus, Provider, Reading};
use crate::ports::{ReadError, ReaderContext, SecretStore};
use crate::providers::{LocalProvider, local_reader};
use crate::store::{Repository, SqliteStore, StoreError};

/// Failures raised while importing or refreshing accounts.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// The provider has no local reader implementation.
    #[error("provider has no local reader")]
    Unsupported,
    /// Persistence layer failed.
    #[error(transparent)]
    Storage(#[from] StoreError),
    /// Local credentials or HTTP usage fetch failed.
    #[error(transparent)]
    Credentials(#[from] ReadError),
    /// Connect / token exchange failed.
    #[error(transparent)]
    Connection(#[from] ConnectionError),
}

/// Accounts imported and failures encountered during one local scan.
#[derive(Debug, Default)]
pub struct ImportReport {
    /// Distinct accounts added or restored by this scan.
    pub imported: usize,
    /// Distinct accounts that were already active in the account list.
    pub existing: usize,
    /// Source and usage failures encountered in the scan.
    pub issues: Vec<ReadError>,
}

/// Coordinates local import, connect, refresh, and disconnect against a repository.
pub struct UsageService<R> {
    repository: R,
}

impl<R: Repository> UsageService<R> {
    /// Creates an account and usage service backed by the supplied repository.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::service::UsageService;
    /// use interquota_core::store::SqliteStore;
    /// let store = SqliteStore::memory().expect("store");
    /// let _service = UsageService::new(store);
    /// ```
    pub const fn new(repository: R) -> Self {
        Self { repository }
    }

    /// Imports every independently identified session for a provider.
    ///
    /// # Errors
    /// Returns an error when the provider is unsupported or an account cannot be saved.
    pub async fn import_local(
        &mut self,
        provider: Provider,
        context: &ReaderContext<'_>,
    ) -> Result<ImportReport, ServiceError> {
        let reader = local_reader(provider).ok_or(ServiceError::Unsupported)?;
        let sessions = match reader.scan(context) {
            Ok(sessions) => sessions,
            Err(error) => {
                return Ok(ImportReport {
                    issues: vec![error],
                    ..ImportReport::default()
                });
            }
        };
        let mut report = ImportReport::default();
        if sessions.is_empty() {
            report.issues.push(ReadError::new(
                AccountStatus::Missing,
                "No local sign-in found",
            ));
        }
        let mut known: std::collections::HashMap<_, _> = self
            .repository
            .accounts()?
            .into_iter()
            .filter(|account| account.provider == provider)
            .map(|account| (account.id.clone(), account))
            .collect();
        let mut seen = std::collections::HashSet::new();
        for result in sessions {
            let session = match result {
                Ok(session) => session,
                Err(error) => {
                    report.issues.push(error);
                    continue;
                }
            };
            // Mark an id as seen only after usage succeeds so a failed CLI
            // attempt can fall back to a matching Desktop session.
            if seen.contains(&session.id) {
                continue;
            }
            let usage = session.usage.await;
            if let Err(error) = &usage {
                report.issues.push(error.clone());
            } else {
                seen.insert(session.id.clone());
            }
            let now = context.clock.unix_seconds();
            if let Some(mut account) = known.remove(&session.id) {
                report.existing += 1;
                // Local discovery must never replace a saved connection.
                if account.source == AccountSource::Connected {
                    if usage.is_ok() {
                        account.updated_at = now;
                        self.save_usage(account, usage)?;
                    }
                    continue;
                }
            } else {
                report.imported += 1;
            }
            let account = Account {
                provider,
                id: session.id,
                label: Some(if provider == Provider::Kiro {
                    usage
                        .as_ref()
                        .ok()
                        .and_then(|usage| usage.label.as_deref())
                        .filter(|label| label.contains('@'))
                        .map_or(session.label, str::to_owned)
                } else {
                    session.label
                }),
                source: AccountSource::Local,
                status: AccountStatus::Imported,
                updated_at: now,
                error: None,
            };
            self.save_usage(account, usage)?;
        }
        Ok(report)
    }

    fn save_usage(
        &mut self,
        mut account: Account,
        usage: Result<crate::providers::ProviderUsage, ReadError>,
    ) -> Result<Account, StoreError> {
        let reading = match usage {
            Ok(usage) => {
                account.status = AccountStatus::Ready;
                account.error = None;
                Some(Reading {
                    provider: account.provider,
                    account_id: account.id.clone(),
                    observed_at: account.updated_at,
                    account_label: account.label.clone(),
                    plan: usage.plan,
                    windows: usage.windows,
                    note: usage.note,
                })
            }
            Err(error) => {
                account.status = error.status;
                account.error = Some(error.message.to_owned());
                None
            }
        };
        self.repository.save(&account, reading.as_ref())?;
        Ok(account)
    }

    /// Saves an authorized account and its credential, retaining prior usage if the endpoint failed.
    ///
    /// # Errors
    /// Returns an error when the secret or account cannot be saved.
    pub fn save_connection(
        &mut self,
        connection: ConnectedAccount,
        secrets: &dyn SecretStore,
        now: i64,
    ) -> Result<Account, ServiceError> {
        let account = connection.account(now);
        let previous = secrets.get(account.provider, &account.id)?;
        let encoded = connection.encoded_credential(previous.as_deref())?;
        secrets.put(account.provider, &account.id, &encoded)?;
        let provider = account.provider;
        let id = account.id.clone();
        match self.save_usage(account, connection.usage) {
            Ok(account) => Ok(account),
            Err(error) => {
                if let Some(previous) = previous {
                    secrets.put(provider, &id, &previous)?;
                } else {
                    secrets.delete(provider, &id)?;
                }
                Err(error.into())
            }
        }
    }

    /// Refreshes the selected, active account with the same identity.
    ///
    /// # Errors
    /// Returns an error when storage fails or the account is disconnected.
    pub async fn refresh_account(
        &mut self,
        provider: Provider,
        id: &str,
        secrets: &dyn SecretStore,
        context: &ReaderContext<'_>,
    ) -> Result<Account, ServiceError> {
        let mut account = self
            .repository
            .accounts()?
            .into_iter()
            .find(|account| account.provider == provider && account.id == id)
            .ok_or(ConnectionError::MissingCredential)?;
        let usage = if account.source == AccountSource::Connected {
            connection::refresh(&account, secrets, context).await
        } else {
            refresh_local_account(provider, id, context).await
        };
        account.updated_at = context.clock.unix_seconds();
        Ok(self.save_usage(account, usage)?)
    }

    /// # Errors
    /// Returns a storage error or an unsupported-provider error. Reader failures
    /// become account states and do not erase the last successful observation.
    pub async fn refresh_local(
        &mut self,
        provider: Provider,
        context: &ReaderContext<'_>,
    ) -> Result<Account, ServiceError> {
        let reader = local_reader(provider).ok_or(ServiceError::Unsupported)?;
        self.refresh_with(reader, context).await
    }

    /// # Errors
    /// Returns an error when account metadata or a reading cannot be persisted.
    pub async fn refresh_with(
        &mut self,
        reader: &dyn LocalProvider,
        context: &ReaderContext<'_>,
    ) -> Result<Account, ServiceError> {
        let provider = reader.provider();
        let id = format!("local:{}", provider.slug());
        let previous = self
            .repository
            .accounts()?
            .into_iter()
            .find(|account| account.provider == provider && account.id == id);
        let now = context.clock.unix_seconds();
        let usage = reader.read(context).await;
        let label = usage
            .as_ref()
            .ok()
            .and_then(|usage| usage.label.clone())
            .or_else(|| previous.and_then(|account| account.label));
        let account = Account {
            provider,
            id,
            label,
            source: AccountSource::Local,
            status: AccountStatus::Imported,
            updated_at: now,
            error: None,
        };
        Ok(self.save_usage(account, usage)?)
    }

    /// Returns the repository after account operations finish.
    pub fn into_repository(self) -> R {
        self.repository
    }
}

async fn refresh_local_account(
    provider: Provider,
    id: &str,
    context: &ReaderContext<'_>,
) -> Result<crate::providers::ProviderUsage, ReadError> {
    let reader = local_reader(provider).ok_or(ReadError::new(
        AccountStatus::InvalidData,
        "This provider has no local sign-in",
    ))?;
    let mut error = None;
    for session in reader.scan(context)? {
        match session {
            Ok(session) if session.id == id => match session.usage.await {
                Ok(usage) => return Ok(usage),
                Err(issue)
                    if matches!(
                        issue.status,
                        AccountStatus::Unauthorized | AccountStatus::Expired
                    ) =>
                {
                    error.get_or_insert(issue);
                }
                Err(issue) => return Err(issue),
            },
            Ok(_) => {}
            Err(issue) => {
                error.get_or_insert(issue);
            }
        }
    }
    Err(error.unwrap_or_else(|| {
        ReadError::new(
            AccountStatus::Missing,
            "No matching local session. Switch to this account in the provider app, then refresh.",
        )
    }))
}

impl UsageService<SqliteStore> {
    /// Disconnects an active account while preserving its historical readings.
    ///
    /// # Errors
    /// Returns an error when account state or an InterQuota-owned secret cannot be updated.
    pub fn disconnect(
        &mut self,
        provider: Provider,
        id: &str,
        secrets: &dyn SecretStore,
    ) -> Result<(), ServiceError> {
        let connected = self.repository.accounts()?.iter().any(|account| {
            account.provider == provider
                && account.id == id
                && account.source == AccountSource::Connected
        });
        let previous = if connected {
            let previous = secrets.get(provider, id)?;
            secrets.delete(provider, id)?;
            previous
        } else {
            None
        };
        if let Err(error) = self.repository.disable_account(provider, id) {
            if let Some(previous) = previous {
                secrets.put(provider, id, &previous)?;
            }
            return Err(error.into());
        }
        Ok(())
    }
}
