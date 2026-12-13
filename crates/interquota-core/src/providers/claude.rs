use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, get_request, number,
    text, timestamp,
};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, request_json, token};

pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Claude
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let path = context.locations.home.join(".claude/.credentials.json");
        let auth = match context.files.read(&path)? {
            Some(bytes) => {
                let parsed = parse_credentials(&bytes);
                #[cfg(target_os = "macos")]
                let parsed = match parsed {
                    Ok(auth) => Ok(auth),
                    Err(error) => match context.external.lookup("Claude Code-credentials", "")? {
                        Some(bytes) => parse_credentials(&bytes),
                        None => Err(error),
                    },
                };
                parsed?
            }
            None => {
                #[cfg(target_os = "macos")]
                {
                    let bytes = context
                        .external
                        .lookup("Claude Code-credentials", "")?
                        .ok_or(ReadError::new(
                            AccountStatus::Missing,
                            "Claude login is absent",
                        ))?;
                    parse_credentials(&bytes)?
                }
                #[cfg(not(target_os = "macos"))]
                {
                    return Err(ReadError::new(
                        AccountStatus::Missing,
                        "Claude login is absent",
                    ));
                }
            }
        };
        let oauth = at(&auth, &["claudeAiOauth"]).ok_or(ReadError::new(
            AccountStatus::InvalidData,
            "Claude OAuth credentials are missing",
        ))?;
        let access = token(oauth.get("accessToken"))?;
        let profile = context
            .files
            .read(&context.locations.home.join(".claude.json"))?
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        let identity = profile
            .as_ref()
            .and_then(|profile| at(profile, &["oauthAccount"]));
        let email = identity
            .and_then(|profile| text(profile, &["emailAddress"]))
            .or_else(|| super::jwt_claims(&access).and_then(|claims| text(&claims, &["email"])));
        let subject = identity
            .and_then(|profile| text(profile, &["accountUuid"]))
            .or_else(|| super::jwt_claims(&access).and_then(|claims| text(&claims, &["sub"])));
        let organization = identity.and_then(|profile| text(profile, &["organizationUuid"]));
        let refresh = text(oauth, &["refreshToken"]);
        let identity = subject
            .as_deref()
            .or(email.as_deref())
            .or(refresh.as_deref())
            .unwrap_or(&access);
        let id = super::account_id(&[identity, organization.as_deref().unwrap_or_default()]);
        let label = match (email, organization) {
            (Some(email), Some(org)) => format!("{email} · {}", super::short_scope(&org)),
            (Some(email), None) => email,
            (None, _) => format!("Local Claude sign-in · {}", super::short_scope(&id)),
        };
        let expiry = super::time_at(oauth, &["expiresAt"]);
        let subscription = text(oauth, &["subscriptionType"]);
        let session = LocalSession::new(id, label, async move {
            if expiry.is_some_and(|expiry| expiry <= context.clock.unix_seconds()) {
                return Err(ReadError::new(
                    AccountStatus::Expired,
                    "Claude login has expired",
                ));
            }

            fetch_usage(context, &access, subscription).await
        });
        Ok(vec![Ok(session)])
    }
}

fn parse_credentials(bytes: &[u8]) -> Result<serde_json::Value, ReadError> {
    let auth: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| {
        ReadError::new(
            AccountStatus::InvalidData,
            "Claude credentials are invalid JSON",
        )
    })?;
    let oauth = at(&auth, &["claudeAiOauth"]).ok_or(ReadError::new(
        AccountStatus::InvalidData,
        "Claude OAuth credentials are missing",
    ))?;
    token(oauth.get("accessToken"))?;
    Ok(auth)
}

/// Reads Claude quota windows for an existing access token.
pub async fn fetch_usage(
    context: &ReaderContext<'_>,
    access: &str,
    label: Option<String>,
) -> Result<ProviderUsage, ReadError> {
    let body = request_json(
        context.http,
        get_request(
            "https://api.anthropic.com/api/oauth/usage",
            vec![
                bearer(access),
                ("anthropic-beta", "oauth-2025-04-20".to_owned()),
            ],
        ),
    )
    .await?;
    let windows = [("5h", "five_hour"), ("Wk", "seven_day")]
        .into_iter()
        .map(|(label, key)| {
            let block = body.get(key).unwrap_or(&serde_json::Value::Null);
            UsageWindow::new(
                label,
                number(block, &["utilization"]).and_then(remaining_from_used),
                block.get("resets_at").and_then(timestamp),
            )
        })
        .collect();
    Ok(ProviderUsage::new(label, windows))
}
