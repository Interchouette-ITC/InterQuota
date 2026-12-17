use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, get_request, number,
    text, timestamp,
};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, request_json, token};

/// Local Claude Code / desktop credential reader.
pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Claude
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let code = code_session(context);
        match (code, desktop::session(context)) {
            (Err(error), None) => Err(error),
            (Err(error), Some(desktop)) if error.status == AccountStatus::Missing => {
                Ok(vec![desktop])
            }
            (code, desktop) => Ok(std::iter::once(code).chain(desktop).collect()),
        }
    }
}

fn code_session<'a>(context: &'a ReaderContext<'a>) -> Result<LocalSession<'a>, ReadError> {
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
    Ok(LocalSession::new(id, label, async move {
        if expiry.is_some_and(|expiry| expiry <= context.clock.unix_seconds()) {
            return Err(ReadError::new(
                AccountStatus::Expired,
                "Claude login has expired",
            ));
        }

        fetch_usage(context, &access, subscription).await
    }))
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
    plan: Option<String>,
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
    Ok(ProviderUsage::new(plan.clone(), usage_windows(&body)).with_plan(plan))
}

fn usage_windows(body: &serde_json::Value) -> Vec<UsageWindow> {
    [("5h", "five_hour"), ("Wk", "seven_day")]
        .into_iter()
        .map(|(label, key)| {
            let block = body.get(key).unwrap_or(&serde_json::Value::Null);
            UsageWindow::new(
                label,
                number(block, &["utilization"]).and_then(remaining_from_used),
                block.get("resets_at").and_then(timestamp),
            )
        })
        .collect()
}

/// Claude Desktop keeps its claude.ai session in an encrypted Chromium cookie store.
mod desktop {
    use std::path::Path;

    use super::super::chromium::{self, CookieKeys};
    use super::super::{LocalSession, ProviderUsage, get_request, text};
    use crate::model::AccountStatus;
    use crate::ports::{ReadError, ReaderContext, request_json};

    const APPLICATION: &str = "Claude";
    const HOSTS: [&str; 2] = [".claude.ai", "claude.ai"];
    pub(super) const NO_LIMITS: &str = "No usage limits on this plan";
    // claude.ai rejects requests that do not present a browser user agent.
    #[cfg(target_os = "macos")]
    const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";
    #[cfg(windows)]
    const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";
    #[cfg(not(any(target_os = "macos", windows)))]
    const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/156.0.0.0 Safari/537.36";

    /// Returns `None` when Claude Desktop is not installed or not signed in.
    pub(super) fn session<'a>(
        context: &'a ReaderContext<'a>,
    ) -> Option<Result<LocalSession<'a>, ReadError>> {
        let directory = context.locations.config.join(APPLICATION);
        let config = match context.files.read(&directory.join("config.json")) {
            Ok(config) => config?,
            Err(error) => return Some(Err(error)),
        };
        let config = serde_json::from_slice::<serde_json::Value>(&config).ok()?;
        let organization = text(&config, &["lastActiveOrgUuid"])
            .filter(|org| org.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))?;
        let cookie = match signed_in_cookie(context, &directory) {
            Ok(cookie) => cookie?,
            Err(error) => return Some(Err(error)),
        };
        Some(
            CookieKeys::load(context, APPLICATION, &directory)
                .and_then(|keys| chromium::decrypt(&cookie, &keys))
                .and_then(|key| {
                    let key = key.trim().to_owned();
                    if key.is_empty() {
                        return Err(ReadError::new(
                            AccountStatus::InvalidData,
                            "Claude Desktop session is empty",
                        ));
                    }
                    let account = text(&config, &["lastKnownAccountUuid"]);
                    let id = super::super::account_id(&[
                        account.as_deref().unwrap_or(&organization),
                        &organization,
                    ]);
                    let label = format!(
                        "Claude Desktop · {}",
                        super::super::short_scope(&organization)
                    );
                    Ok(LocalSession::new(id, label, async move {
                        fetch_usage(context, &key, &organization).await
                    }))
                }),
        )
    }

    fn signed_in_cookie(
        context: &ReaderContext<'_>,
        directory: &Path,
    ) -> Result<Option<crate::ports::ChromiumCookie>, ReadError> {
        for path in [directory.join("Network/Cookies"), directory.join("Cookies")] {
            if let Some(cookie) = context
                .files
                .read_chromium_cookie(&path, &HOSTS, "sessionKey")?
            {
                return Ok(Some(cookie));
            }
        }
        Ok(None)
    }

    async fn fetch_usage(
        context: &ReaderContext<'_>,
        session: &str,
        organization: &str,
    ) -> Result<ProviderUsage, ReadError> {
        let headers = || {
            vec![
                ("cookie", format!("sessionKey={session}")),
                ("user-agent", USER_AGENT.to_owned()),
                ("accept", "application/json".to_owned()),
            ]
        };
        let body = request_json(
            context.http,
            get_request(
                &format!("https://claude.ai/api/organizations/{organization}/usage"),
                headers(),
            ),
        )
        .await?;
        let plan = match request_json(
            context.http,
            get_request(
                &format!("https://claude.ai/api/organizations/{organization}"),
                headers(),
            ),
        )
        .await
        {
            Ok(body) => organization_plan(&body),
            Err(error) => {
                log::debug!("Claude Desktop organization unavailable: {error}");
                None
            }
        };
        let limited = ["five_hour", "seven_day"]
            .iter()
            .any(|key| body.get(key).is_some_and(|block| !block.is_null()));
        if !limited {
            let mut usage = ProviderUsage::new(None, Vec::new()).with_plan(plan);
            usage.note = Some(NO_LIMITS.to_owned());
            return Ok(usage);
        }
        Ok(ProviderUsage::new(None, super::usage_windows(&body)).with_plan(plan))
    }

    /// Maps claude.ai organization capabilities and rate tier to a plan name.
    fn organization_plan(body: &serde_json::Value) -> Option<String> {
        let capabilities = body.get("capabilities")?.as_array()?;
        let has = |name: &str| capabilities.iter().any(|item| item.as_str() == Some(name));
        let tier = text(body, &["rate_limit_tier"]).unwrap_or_default();
        let plan = if has("claude_max") {
            if tier.contains("20x") {
                "Max 20x"
            } else if tier.contains("5x") {
                "Max 5x"
            } else {
                "Max"
            }
        } else if has("enterprise") {
            "Enterprise"
        } else if has("raven") {
            "Team"
        } else if has("claude_pro") {
            "Pro"
        } else {
            "Free"
        };
        Some(plan.to_owned())
    }
}
