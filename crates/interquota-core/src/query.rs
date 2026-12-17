//! Read facade over stored accounts and local presence detection.

use crate::model::{Account, AccountSource, Provider, Reading};
use crate::ports::ReaderContext;
use crate::providers::local_reader;
use crate::robot::{RobotAccountUsage, robot_account_usage, robot_providers};
use crate::store::{Repository, SqliteStore, StoreError};

/// Whether an account should appear in user-facing lists.
#[must_use]
pub fn is_listed_account(account: &Account) -> bool {
    account.source != AccountSource::Local
        || account.id != format!("local:{}", account.provider.slug())
}

/// Enabled accounts with legacy provider-wide local slots removed.
///
/// # Errors
/// Returns a store error when accounts cannot be read.
pub fn list_accounts(store: &impl Repository) -> Result<Vec<Account>, StoreError> {
    let mut accounts = store.accounts()?;
    accounts.retain(is_listed_account);
    Ok(accounts)
}

/// Accounts filtered by optional provider slug.
///
/// # Errors
/// Returns a store error when accounts cannot be read, or when the slug is unknown.
pub fn list_accounts_for(
    store: &impl Repository,
    provider: Option<Provider>,
) -> Result<Vec<Account>, StoreError> {
    let mut accounts = list_accounts(store)?;
    if let Some(provider) = provider {
        accounts.retain(|account| account.provider == provider);
    }
    Ok(accounts)
}

/// Latest reading for one account.
///
/// # Errors
/// Returns a store error when the reading cannot be decoded.
pub fn latest_reading(
    store: &SqliteStore,
    provider: Provider,
    account_id: &str,
) -> Result<Option<Reading>, StoreError> {
    store.latest(provider, account_id)
}

/// Account plus latest reading pairs in provider order.
///
/// # Errors
/// Returns a store error when accounts or readings cannot be loaded.
pub fn account_usage(
    store: &SqliteStore,
    provider: Option<Provider>,
    account_id: Option<&str>,
    now_unix: i64,
) -> Result<Vec<RobotAccountUsage>, StoreError> {
    let accounts = list_accounts_for(store, provider)?;
    let mut rows = Vec::new();
    for account in accounts {
        if let Some(wanted) = account_id
            && account.id != wanted
        {
            continue;
        }
        let reading = store.latest(account.provider, &account.id)?;
        rows.push(robot_account_usage(&account, reading.as_ref(), now_unix));
    }
    rows.sort_by(|left, right| {
        left.provider
            .cmp(&right.provider)
            .then_with(|| left.account.cmp(&right.account))
    });
    Ok(rows)
}

/// Bounded history for one account.
///
/// # Errors
/// Returns a store error when history cannot be read.
pub fn history(
    store: &impl Repository,
    provider: Provider,
    account_id: &str,
    limit: u32,
) -> Result<Vec<Reading>, StoreError> {
    store.history(provider, account_id, limit)
}

/// Local detect result for one provider.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetectResult {
    /// Provider inspected.
    pub provider: Provider,
    /// Whether a local reader exists.
    pub supported: bool,
    /// Number of discoverable local sessions when supported.
    pub sessions: Option<usize>,
    /// First discovery error message when scanning fails.
    pub error: Option<String>,
}

/// Probes local presence for each provider that supports import.
#[must_use]
pub fn detect_local(context: &ReaderContext<'_>) -> Vec<DetectResult> {
    Provider::ALL
        .into_iter()
        .map(|provider| {
            local_reader(provider).map_or(
                DetectResult {
                    provider,
                    supported: false,
                    sessions: None,
                    error: None,
                },
                |reader| match reader.scan(context) {
                    Ok(sessions) => DetectResult {
                        provider,
                        supported: true,
                        sessions: Some(sessions.len()),
                        error: None,
                    },
                    Err(error) => DetectResult {
                        provider,
                        supported: true,
                        sessions: None,
                        error: Some(error.message.to_owned()),
                    },
                },
            )
        })
        .collect()
}

/// Provider capability list used by CLI and MCP.
#[must_use]
pub fn list_providers() -> Vec<crate::robot::RobotProvider> {
    robot_providers()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AccountStatus, UsageWindow};

    #[test]
    fn listed_accounts_drop_legacy_local_slots() {
        let keep = Account {
            provider: Provider::Codex,
            id: "account:abc".to_owned(),
            label: Some("a@b.c".to_owned()),
            source: AccountSource::Local,
            status: AccountStatus::Ready,
            updated_at: 1,
            error: None,
        };
        let drop = Account {
            provider: Provider::Codex,
            id: "local:codex".to_owned(),
            label: None,
            source: AccountSource::Local,
            status: AccountStatus::Ready,
            updated_at: 1,
            error: None,
        };
        assert!(is_listed_account(&keep));
        assert!(!is_listed_account(&drop));
    }

    #[test]
    fn account_usage_builds_robot_rows() {
        let mut store = SqliteStore::memory().unwrap();
        let account = Account {
            provider: Provider::Cursor,
            id: "acc-1".to_owned(),
            label: Some("dev@example.com".to_owned()),
            source: AccountSource::Local,
            status: AccountStatus::Ready,
            updated_at: 10,
            error: None,
        };
        let reading = Reading {
            provider: Provider::Cursor,
            account_id: account.id.clone(),
            observed_at: 10,
            account_label: account.label.clone(),
            plan: None,
            windows: vec![UsageWindow::new("Plan", Some(40), Some(100))],
            note: None,
        };
        store.save(&account, Some(&reading)).unwrap();
        let rows = account_usage(&store, None, None, 50).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].account, "dev@example.com");
        assert_eq!(rows[0].windows[0].used_percent, Some(60));
        assert_eq!(rows[0].freshness.observed_at, Some(10));
    }
}
