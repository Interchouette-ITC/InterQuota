use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ports::{HttpClient, HttpRequest, Method, ReadError, ReaderContext, request_json};
use crate::providers::{
    ProviderUsage, account_id, antigravity, bearer, claude, codex, cursor, first_text, get_request,
    grok, jwt_claims, kiro, number, opencode_go, text, time_at,
};
use crate::{AccountStatus, Provider, UsageWindow};

use super::ConnectionError;

#[derive(Deserialize, Serialize)]
pub(super) struct Credential {
    pub access: String,
    pub refresh: Option<String>,
    pub expires: Option<i64>,
    pub scope: Option<String>,
}

impl Credential {
    pub(super) fn from_response(response: &Value, now: i64) -> Result<Self, ConnectionError> {
        let response = response
            .get("data")
            .filter(|data| data.is_object())
            .unwrap_or(response);
        let access = first_text(response, &[&["access_token"], &["accessToken"]])
            .ok_or(ConnectionError::InvalidResponse)?;
        let expires = time_at(response, &["expiresAt"])
            .or_else(|| time_at(response, &["expires_at"]))
            .or_else(|| {
                response
                    .get("expires_in")
                    .or_else(|| response.get("expiresIn"))
                    .and_then(Value::as_i64)
                    .and_then(|seconds| now.checked_add(seconds))
            })
            .or_else(|| jwt_claims(&access).and_then(|claims| time_at(&claims, &["exp"])));
        Ok(Self {
            access,
            refresh: first_text(response, &[&["refresh_token"], &["refreshToken"]]),
            expires,
            scope: None,
        })
    }

    pub(super) async fn usage(
        &self,
        provider: Provider,
        context: &ReaderContext<'_>,
    ) -> Result<ProviderUsage, ReadError> {
        match provider {
            Provider::GithubCopilot => copilot_usage(context.http, &self.access).await,
            Provider::Codex => {
                codex::fetch_usage(context, &self.access, self.scope.clone(), None).await
            }
            Provider::Claude => claude::fetch_usage(context, &self.access, None).await,
            Provider::Antigravity => {
                antigravity::fetch_connected_usage(context, self.access.clone()).await
            }
            Provider::Cursor => cursor::fetch_usage(context, &self.access).await,
            Provider::Grok => grok::fetch_usage(context, &self.access, None).await,
            Provider::Kiro => {
                kiro::fetch_usage(
                    context,
                    &self.access,
                    self.scope.as_deref().ok_or(ReadError::new(
                        AccountStatus::InvalidData,
                        "Kiro profile ARN is absent",
                    ))?,
                )
                .await
            }
            Provider::OpencodeGo => opencode_go::fetch_usage(context, self.access.clone()).await,
            Provider::Kimi => Err(ReadError::new(
                AccountStatus::InvalidData,
                "Kimi uses local sign-in",
            )),
        }
    }
}

pub(super) struct Identity {
    pub id: String,
    pub label: String,
}

pub(super) async fn identify(
    provider: Provider,
    http: &dyn HttpClient,
    response: &Value,
    credentials: &mut Credential,
) -> Result<Identity, ConnectionError> {
    let response = response
        .get("data")
        .filter(|data| data.is_object())
        .unwrap_or(response);
    let claims = text(response, &["id_token"])
        .and_then(|token| jwt_claims(&token))
        .or_else(|| jwt_claims(&credentials.access))
        .unwrap_or(Value::Null);

    let (id, label, scope) = match provider {
        Provider::GithubCopilot => github_identity(http, &credentials.access).await?,
        Provider::Codex => codex_identity(&claims, response),
        Provider::Claude => claude_identity(http, response, &credentials.access).await,
        Provider::Antigravity => {
            let profile = profile(
                http,
                "https://www.googleapis.com/oauth2/v2/userinfo",
                &credentials.access,
            )
            .await;
            let label = text(&profile, &["email"]).or_else(|| text(&claims, &["email"]));
            (
                label
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .or_else(|| text(&profile, &["id"]))
                    .or_else(|| text(&claims, &["sub"]))
                    .map(|id| account_id(&[&id])),
                label,
                None,
            )
        }
        Provider::Cursor => {
            let mut label = text(response, &["authId"])
                .filter(|id| id.contains('@'))
                .or_else(|| text(&claims, &["email"]));
            if label.is_none() {
                let request = HttpRequest {
                    method: Method::Post,
                    url: "https://api2.cursor.sh/aiserver.v1.AuthService/GetUserMeta".to_owned(),
                    headers: vec![bearer(&credentials.access)],
                    json: Some(serde_json::json!({})),
                    form: None,
                };
                label = request_json(http, request)
                    .await
                    .ok()
                    .and_then(|profile| text(&profile, &["email"]));
            }
            (
                cursor::subject(&credentials.access).map(|id| account_id(&[&id])),
                label,
                None,
            )
        }
        Provider::Grok => {
            let profile = profile(
                http,
                "https://cli-chat-proxy.grok.com/v1/user",
                &credentials.access,
            )
            .await;
            let label = text(&profile, &["email"])
                .or_else(|| text(&claims, &["email"]))
                .or_else(|| text(&profile, &["firstName"]));
            let id = first_text(&profile, &[&["principalId"], &["userId"], &["email"]])
                .or_else(|| first_text(&claims, &[&["principal_id"], &["sub"], &["email"]]));
            let team = text(&profile, &["teamId"]).or_else(|| text(&claims, &["team_id"]));
            let id = id.map(|id| account_id(&[&id, team.as_deref().unwrap_or_default()]));
            (id, scope_label(label, team.as_deref()), None)
        }
        Provider::Kiro => {
            let arn = first_text(response, &[&["profileArn"], &["profile_arn"], &["arn"]]);
            let label = text(response, &["email"])
                .or_else(|| first_text(&claims, &[&["email"], &["preferred_username"]]));
            (
                arn.as_deref().map(|arn| account_id(&[arn])),
                scope_label(
                    label,
                    arn.as_deref()
                        .map(|arn| arn.rsplit('/').next().unwrap_or(arn)),
                ),
                arn,
            )
        }
        _ => return Err(ConnectionError::Unsupported),
    };

    let id = id.ok_or(ConnectionError::UnknownIdentity)?;
    credentials.scope = scope;
    let label = label.unwrap_or_else(|| {
        format!(
            "{} · {}",
            display_name(provider),
            crate::providers::short_scope(&id)
        )
    });
    Ok(Identity { id, label })
}

type IdentityParts = (Option<String>, Option<String>, Option<String>);

fn codex_identity(claims: &Value, response: &Value) -> IdentityParts {
    let auth = claims
        .get("https://api.openai.com/auth")
        .unwrap_or(&Value::Null);
    let account = first_text(auth, &[&["chatgpt_account_id"], &["account_id"]])
        .or_else(|| text(response, &["account_id"]));
    let org = first_text(auth, &[&["chatgpt_organization_id"], &["organization_id"]]);
    let label = text(claims, &["email"]);
    let id = first_text(claims, &[&["sub"], &["email"]])
        .or_else(|| first_text(auth, &[&["chatgpt_user_id"], &["user_id"]]));
    let id = id.map(|id| {
        account_id(&[
            &id,
            account.as_deref().unwrap_or_default(),
            org.as_deref().unwrap_or_default(),
        ])
    });
    (
        id,
        scope_label(label, org.as_deref().or(account.as_deref())),
        account,
    )
}

async fn claude_identity(http: &dyn HttpClient, response: &Value, access: &str) -> IdentityParts {
    let profile = profile(http, "https://api.anthropic.com/api/oauth/profile", access).await;
    let fields = &[&["account", "email"][..], &["account", "email_address"]];
    let email = first_text(&profile, fields).or_else(|| first_text(response, fields));
    let id = text(&profile, &["account", "uuid"])
        .or_else(|| text(response, &["account", "uuid"]))
        .or_else(|| email.clone());
    let org = text(&profile, &["organization", "uuid"])
        .or_else(|| text(response, &["organization", "uuid"]));
    let id = id.map(|id| account_id(&[&id, org.as_deref().unwrap_or_default()]));
    (id, scope_label(email, org.as_deref()), None)
}

pub(super) fn key_identity(key: &str) -> Identity {
    let id = account_id(&[key]);
    Identity {
        label: format!("OpenCode Go key · {}", crate::providers::short_scope(&id)),
        id,
    }
}

const fn display_name(provider: Provider) -> &'static str {
    match provider {
        Provider::GithubCopilot => "GitHub",
        Provider::Codex => "Codex",
        Provider::Claude => "Claude",
        Provider::Antigravity => "Antigravity",
        Provider::Cursor => "Cursor",
        Provider::Grok => "Grok",
        Provider::Kiro => "Kiro",
        Provider::OpencodeGo => "OpenCode Go",
        Provider::Kimi => "Kimi",
    }
}

fn scope_label(label: Option<String>, scope: Option<&str>) -> Option<String> {
    match (label, scope) {
        (Some(label), Some(scope)) => Some(format!(
            "{label} · {}",
            crate::providers::short_scope(scope)
        )),
        (Some(label), None) => Some(label),
        (None, Some(scope)) => Some(crate::providers::short_scope(scope)),
        (None, None) => None,
    }
}

async fn profile(http: &dyn HttpClient, url: &str, access: &str) -> Value {
    request_json(
        http,
        get_request(
            url,
            vec![bearer(access), ("user-agent", "InterQuota".to_owned())],
        ),
    )
    .await
    .unwrap_or(Value::Null)
}

async fn github_identity(
    http: &dyn HttpClient,
    access: &str,
) -> Result<(Option<String>, Option<String>, Option<String>), ReadError> {
    let accept = "application/vnd.github+json";
    let user = request_json(
        http,
        github_request("https://api.github.com/user", bearer(access), accept),
    )
    .await?;
    let id = user
        .get("id")
        .and_then(Value::as_u64)
        .map(|id| account_id(&[&id.to_string()]));
    let email = if let Some(email) = text(&user, &["email"]) {
        Some(email)
    } else {
        request_json(
            http,
            github_request("https://api.github.com/user/emails", bearer(access), accept),
        )
        .await
        .ok()
        .and_then(|emails| {
            emails
                .as_array()?
                .iter()
                .find(|email| email.get("primary").and_then(Value::as_bool) == Some(true))
                .and_then(|email| text(email, &["email"]))
        })
    };
    Ok((id, email.or_else(|| text(&user, &["login"])), None))
}

fn github_request(url: &str, authorization: (&'static str, String), accept: &str) -> HttpRequest {
    get_request(
        url,
        vec![
            authorization,
            ("user-agent", "InterQuota".to_owned()),
            ("accept", accept.to_owned()),
        ],
    )
}

async fn copilot_usage(http: &dyn HttpClient, access: &str) -> Result<ProviderUsage, ReadError> {
    let user = request_json(
        http,
        github_request(
            "https://api.github.com/copilot_internal/user",
            ("authorization", format!("token {access}")),
            "application/json",
        ),
    )
    .await?;
    let reset = time_at(&user, &["quota_reset_date"]).or_else(|| {
        let date = text(&user, &["quota_reset_date"])?;
        format!("{date}T00:00:00Z")
            .parse::<jiff::Timestamp>()
            .ok()
            .map(jiff::Timestamp::as_second)
    });
    let windows: Vec<_> = [
        ("Completions", "completions"),
        ("Chat", "chat"),
        ("Premium", "premium_interactions"),
    ]
    .into_iter()
    .map(|(label, name)| {
        let remaining = copilot_remaining(&user, name).and_then(crate::model::bounded_percent);
        UsageWindow::new(label, remaining, reset)
    })
    .collect();
    if windows
        .iter()
        .all(|window| window.remaining_percent.is_none())
    {
        return Err(ReadError::new(
            AccountStatus::InvalidData,
            "GitHub Copilot returned no usable quota snapshots",
        ));
    }
    Ok(ProviderUsage::new(None, windows))
}

fn copilot_remaining(body: &Value, name: &str) -> Option<f64> {
    let quotas = body.get("quota_snapshots")?;
    let snapshot = quotas.get(name).or_else(|| {
        (name == "premium_interactions")
            .then(|| quotas.get("premium_models"))
            .flatten()
    })?;
    number(snapshot, &["percent_remaining"]).or_else(|| {
        let total = number(snapshot, &["entitlement"])?;
        let remaining = number(snapshot, &["remaining"])?;
        (total > 0.0).then_some(100.0 * remaining / total)
    })
}

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;
