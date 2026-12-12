use crate::model::{Account, AccountSource, AccountStatus, Provider, Reading};
use crate::ports::{ReadError, ReaderContext};
use crate::providers::{LocalProvider, local_reader};
use crate::store::{Repository, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("provider has no local reader")]
    Unsupported,
    #[error(transparent)]
    Storage(#[from] StoreError),
}

pub struct UsageService<R> {
    repository: R,
}

impl<R: Repository> UsageService<R> {
    pub const fn new(repository: R) -> Self {
        Self { repository }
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
        let result = reader.read(context).await;
        let (account, reading) = match result {
            Ok(usage) => {
                let label = usage
                    .label
                    .or_else(|| previous.as_ref().and_then(|account| account.label.clone()));
                let reading = Reading {
                    provider,
                    account_id: id.clone(),
                    observed_at: now,
                    account_label: label.clone(),
                    windows: usage.windows,
                    note: usage.note,
                };
                (
                    Account {
                        provider,
                        id,
                        label,
                        source: AccountSource::Local,
                        status: AccountStatus::Ready,
                        updated_at: now,
                        error: None,
                    },
                    Some(reading),
                )
            }
            Err(ReadError { status, message }) => (
                Account {
                    provider,
                    id,
                    label: previous.and_then(|account| account.label),
                    source: AccountSource::Local,
                    status,
                    updated_at: now,
                    error: Some(message.to_owned()),
                },
                None,
            ),
        };
        self.repository.save(&account, reading.as_ref())?;
        Ok(account)
    }

    pub fn into_repository(self) -> R {
        self.repository
    }
}
