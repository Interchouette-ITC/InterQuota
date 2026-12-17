use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, get_request, number,
    time_at,
};
use std::path::PathBuf;

use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, required_json, token};

/// Local `OpenCode` Go credential reader.
pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::OpencodeGo
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let mut sessions = Vec::new();
        for directory in data_directories(context) {
            for credential in context
                .files
                .read_opencode_credentials(&directory.join("opencode.db"))?
            {
                sessions.push(session(context, &credential));
            }
            if let Some(auth) = context.files.read(&directory.join("auth.json"))? {
                let auth = serde_json::from_slice::<serde_json::Value>(&auth).map_err(|_| {
                    ReadError::new(AccountStatus::InvalidData, "OpenCode login is invalid")
                })?;
                if let Some(credential) = auth.get("opencode") {
                    sessions.push(session(context, credential));
                }
            }
        }
        if sessions.is_empty() {
            let auth = required_json(
                context.files,
                &context
                    .locations
                    .data
                    .join("opencode-console/credential.json"),
            )?;
            let access = token(auth.get("access"))?;
            let label = super::text(&auth, &["email"])
                .unwrap_or_else(|| "Local OpenCode Go sign-in".to_owned());
            let key = super::account_id(&[&access]);
            sessions.push(Ok(LocalSession::new(
                key,
                label,
                fetch_usage(context, access),
            )));
        }
        sessions.sort_by_key(Result::is_err);
        Ok(sessions)
    }
}

/// `OpenCode` keeps its data under the XDG data directory on every platform.
fn data_directories(context: &ReaderContext<'_>) -> Vec<PathBuf> {
    let mut directories = vec![context.locations.data.join("opencode")];
    let xdg = context.locations.home.join(".local/share/opencode");
    if !directories.contains(&xdg) {
        directories.push(xdg);
    }
    directories
}

/// Reads an `OpenCode` console sign-in (OAuth) or a saved `OpenCode` API key.
fn session<'a>(
    context: &'a ReaderContext<'a>,
    credential: &serde_json::Value,
) -> Result<LocalSession<'a>, ReadError> {
    let access = token(credential.get("access").or_else(|| credential.get("key")))?;
    let metadata = credential
        .get("metadata")
        .unwrap_or(&serde_json::Value::Null);
    let account = super::text(metadata, &["accountID"]);
    let organization = super::text(metadata, &["orgID"]);
    let id = match (&account, &organization) {
        (Some(account), Some(organization)) => super::account_id(&[account, organization]),
        _ => super::account_id(&[&access]),
    };
    let label = match (
        super::text(metadata, &["email"]),
        super::text(metadata, &["orgName"]),
    ) {
        (Some(email), Some(org)) => format!("{email} · {org}"),
        (Some(email), None) => email,
        (None, _) => format!("Local OpenCode sign-in · {}", super::short_scope(&id)),
    };
    let expiry = credential
        .get("expires")
        .and_then(serde_json::Value::as_i64)
        .map(|ms| ms / 1000);
    Ok(LocalSession::new(id, label, async move {
        if expiry.is_some_and(|expiry| expiry <= context.clock.unix_seconds()) {
            return Err(ReadError::new(
                AccountStatus::Expired,
                "OpenCode login has expired",
            ));
        }
        fetch_workspace_usage(context, &access, organization.as_deref()).await
    }))
}

const NO_SUBSCRIPTION: &str = "OpenCode reports no quota for Free";

/// Reads `OpenCode` Go limits using the bearer key.
pub async fn fetch_usage(
    context: &ReaderContext<'_>,
    access: String,
) -> Result<ProviderUsage, ReadError> {
    fetch_workspace_usage(context, &access, None).await
}

async fn fetch_workspace_usage(
    context: &ReaderContext<'_>,
    access: &str,
    organization: Option<&str>,
) -> Result<ProviderUsage, ReadError> {
    let mut headers = vec![bearer(access), ("user-agent", "InterQuota/0.1".to_owned())];
    if let Some(organization) = organization {
        headers.push(("x-opencode-org-id", organization.to_owned()));
    }
    let response = context
        .http
        .send(get_request("https://opencode.ai/zen/go/v1/usage", headers))
        .await?;
    if response.status == 403 && !response.challenge {
        // `EntitlementError` means the token is valid but the workspace has no Go
        // plan, so it maps to usage without windows instead of an auth failure.
        if at(&response.json, &["error", "type"]).and_then(serde_json::Value::as_str)
            == Some("EntitlementError")
        {
            let mut usage = ProviderUsage::new(None, Vec::new());
            usage.plan = Some("Free".to_owned());
            usage.note = Some(NO_SUBSCRIPTION.to_owned());
            return Ok(usage);
        }
        return Err(ReadError::new(
            crate::model::AccountStatus::Unauthorized,
            "OpenCode Go subscription is unavailable",
        ));
    }
    let body = match response.status {
        200..=299 => response.json,
        401 => {
            return Err(ReadError::new(
                crate::model::AccountStatus::Unauthorized,
                "OpenCode login was rejected",
            ));
        }
        _ => {
            return Err(ReadError::new(
                crate::model::AccountStatus::Unavailable,
                "OpenCode usage request failed",
            ));
        }
    };
    let names = [("rolling", "5h"), ("weekly", "Wk"), ("monthly", "Mo")];
    let mut windows = names
        .into_iter()
        .filter_map(|(key, label)| {
            let entry = at(&body, &["usage", key])?;
            let used = number(entry, &["percent"])?;
            let mut reset = time_at(entry, &["resetsAt"]);
            if key == "rolling"
                && used == 0.0
                && reset.is_some_and(|when| {
                    when.checked_sub(context.clock.unix_seconds())
                        .is_some_and(|seconds| seconds >= 5 * 3600 - 120)
                })
            {
                reset = None;
            }
            Some(UsageWindow::new(label, remaining_from_used(used), reset))
        })
        .collect::<Vec<_>>();
    windows.shrink_to_fit();
    let mut result = ProviderUsage::new(None, windows);
    result.plan = Some("Go".to_owned());
    if result.windows.is_empty() {
        result.note = Some("No usage windows reported".to_owned());
    }
    Ok(result)
}
