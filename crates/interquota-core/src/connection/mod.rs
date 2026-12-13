//! Browser sign-in and connected accounts for the desktop Providers page.

mod account;
mod protocol;

use std::time::Duration;

use tokio::time::Instant;

use crate::ports::{HttpClient, ReadError, ReaderContext, SecretStore};
use crate::providers::ProviderUsage;
use crate::{Account, AccountStatus, Provider};

use account::{Credential, Identity};

/// A failure during sign-in, identity lookup, or credential storage.
#[derive(Debug, thiserror::Error)]
pub enum ConnectionError {
    #[error("This provider uses local sign-in")]
    Unsupported,
    #[error("The browser sign-in expired. Start a new connection.")]
    Expired,
    #[error("The provider denied authorization. Sign in again.")]
    Denied,
    #[error("The provider returned an invalid sign-in response")]
    InvalidResponse,
    #[error("The authorization code or callback did not match this sign-in")]
    InvalidCallback,
    #[error("Could not open a local callback listener")]
    CallbackPort,
    #[error("Could not generate an authorization challenge")]
    Random,
    #[error("The provider did not return an account identity")]
    UnknownIdentity,
    #[error("Enter a valid OpenCode Go key")]
    InvalidKey,
    #[error("No saved credential is available. Sign in again.")]
    MissingCredential,
    #[error(transparent)]
    Request(#[from] ReadError),
}

/// A single browser sign-in attempt. Drop it to release any pending callback listener.
pub struct ConnectAttempt {
    provider: Provider,
    start: protocol::Start,
    expires: Instant,
}

impl ConnectAttempt {
    /// Prepares the provider's browser URL and, where needed, obtains a device code.
    ///
    /// # Errors
    /// Returns an error when the protocol cannot start or the provider refuses the request.
    pub async fn begin(provider: Provider, http: &dyn HttpClient) -> Result<Self, ConnectionError> {
        let start = protocol::start(provider, http).await?;
        let expires = Instant::now() + start.valid_for;
        Ok(Self {
            provider,
            start,
            expires,
        })
    }

    /// Returns the browser verification or sign-in address.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.start.url
    }

    /// Returns the short code the user can enter in the browser, when required.
    #[must_use]
    pub fn user_code(&self) -> Option<&str> {
        self.start.user_code.as_deref()
    }

    /// Returns whether the provider requires the user to paste a browser code.
    #[must_use]
    pub fn needs_code(&self) -> bool {
        self.provider == Provider::Claude
    }

    /// Completes authorization and fetches the provider account and current usage.
    ///
    /// # Errors
    /// Returns an error when authorization fails or an account identity cannot be determined.
    pub async fn complete(
        self,
        context: &ReaderContext<'_>,
        code: Option<&str>,
    ) -> Result<ConnectedAccount, ConnectionError> {
        let response = self
            .start
            .flow
            .complete(self.provider, context.http, self.expires, code)
            .await?;
        let mut credentials = Credential::from_response(&response, context.clock.unix_seconds())?;
        let identity =
            account::identify(self.provider, context.http, &response, &mut credentials).await?;
        let usage = credentials.usage(self.provider, context).await;
        Ok(ConnectedAccount {
            provider: self.provider,
            identity,
            credentials,
            usage,
        })
    }
}

/// A successfully identified account and credentials ready to save.
pub struct ConnectedAccount {
    provider: Provider,
    identity: Identity,
    credentials: Credential,
    pub(crate) usage: Result<ProviderUsage, ReadError>,
}

impl ConnectedAccount {
    /// Checks an `OpenCode` Go key with the usage endpoint before allowing it to be saved.
    ///
    /// # Errors
    /// Returns an error if the key is empty, invalid, or the usage endpoint is unavailable.
    pub async fn from_opencode_key(
        key: &str,
        context: &ReaderContext<'_>,
    ) -> Result<Self, ConnectionError> {
        let key = key.trim();
        if key.is_empty()
            || key.len() > 4096
            || key.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(ConnectionError::InvalidKey);
        }
        let provider = Provider::OpencodeGo;
        let identity = account::key_identity(key);
        let credentials = Credential {
            access: key.to_owned(),
            refresh: None,
            expires: None,
            scope: None,
        };
        let usage = credentials.usage(provider, context).await?;
        Ok(Self {
            provider,
            identity,
            credentials,
            usage: Ok(usage),
        })
    }

    pub(crate) fn account(&self, now: i64) -> Account {
        Account {
            provider: self.provider,
            id: self.identity.id.clone(),
            label: Some(self.identity.label.clone()),
            source: crate::AccountSource::Connected,
            status: AccountStatus::Imported,
            updated_at: now,
            error: None,
        }
    }

    pub(crate) fn encoded_credential(
        &self,
        previous: Option<&str>,
    ) -> Result<String, ConnectionError> {
        let mut encoded = serde_json::to_value(&self.credentials)
            .map_err(|_| ConnectionError::InvalidResponse)?;
        if self.credentials.refresh.is_none()
            && let Some(previous) = previous
            && let Ok(previous) = serde_json::from_str::<Credential>(previous)
        {
            encoded["refresh"] = serde_json::json!(previous.refresh);
        }
        Ok(encoded.to_string())
    }
}

pub(crate) async fn refresh(
    account: &Account,
    secrets: &dyn SecretStore,
    context: &ReaderContext<'_>,
) -> Result<ProviderUsage, ReadError> {
    let encoded = secrets
        .get(account.provider, &account.id)?
        .ok_or(ReadError::new(
            AccountStatus::Unauthorized,
            "No saved credential. Sign in again.",
        ))?;
    let mut credentials: Credential = serde_json::from_str(&encoded)
        .map_err(|_| ReadError::new(AccountStatus::InvalidData, "Saved credentials are invalid"))?;
    let now = context.clock.unix_seconds();
    let response = if credentials
        .expires
        .is_some_and(|expires| expires <= now + 30)
        && credentials.refresh.is_some()
    {
        Err(ReadError::new(
            AccountStatus::Expired,
            "Saved sign-in expired",
        ))
    } else {
        credentials.usage(account.provider, context).await
    };
    if !matches!(&response, Err(error) if matches!(error.status, AccountStatus::Unauthorized | AccountStatus::Expired))
    {
        return response;
    }
    let Some(token) = credentials.refresh.as_deref() else {
        return response;
    };
    let refreshed = protocol::refresh(account.provider, context.http, token)
        .await
        .map_err(|error| match error {
            ConnectionError::Denied | ConnectionError::Expired => ReadError::new(
                AccountStatus::Unauthorized,
                "Sign-in expired. Reconnect this account.",
            ),
            ConnectionError::Request(error) => error,
            _ => ReadError::new(AccountStatus::Unavailable, "Could not renew this sign-in"),
        })?;
    let mut updated = Credential::from_response(&refreshed, now).map_err(|_| {
        ReadError::new(
            AccountStatus::InvalidData,
            "Provider returned invalid renewed credentials",
        )
    })?;
    updated.scope = credentials.scope.take();
    if updated.refresh.is_none() {
        updated.refresh = credentials.refresh.take();
    }
    let encoded = serde_json::to_string(&updated).map_err(|_| {
        ReadError::new(
            AccountStatus::InvalidData,
            "Could not encode renewed credentials",
        )
    })?;
    secrets.put(account.provider, &account.id, &encoded)?;
    updated.usage(account.provider, context).await
}

/// A bound on the time allowed to establish a browser sign-in.
pub const START_TIMEOUT: Duration = Duration::from_secs(30);
