use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, bearer, get_request, jwt_claims,
    number, text, time_at,
};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, request_json, required_json, token};

/// Local Codex / `ChatGPT` auth reader.
pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let auth = required_json(context.files, &context.locations.codex.join("auth.json"))?;
        let session = auth.get("tokens").filter(|tokens| tokens.is_object());
        if let Some(key) = text(&auth, &["OPENAI_API_KEY"])
            && (session.is_none()
                || text(&auth, &["auth_mode"])
                    .is_some_and(|mode| mode.eq_ignore_ascii_case("apikey")))
        {
            let id = super::account_id(&[&key]);
            let label = format!("Codex API key · {}", super::short_scope(&id));
            return Ok(vec![Ok(LocalSession::new(id, label, async {
                Err(ReadError::new(
                    AccountStatus::Missing,
                    "Codex API-key login has no usage window",
                ))
            }))]);
        }
        let session = session.ok_or(ReadError::new(
            AccountStatus::InvalidData,
            "Codex OAuth credentials are missing",
        ))?;
        let access = token(session.get("access_token"))?;
        let claims = text(session, &["id_token"])
            .and_then(|id| jwt_claims(&id))
            .or_else(|| jwt_claims(&access));
        let account_id = claims
            .as_ref()
            .and_then(|claims| {
                text(claims, &["https://api.openai.com/auth", "account_id"]).or_else(|| {
                    text(
                        claims,
                        &["https://api.openai.com/auth", "chatgpt_account_id"],
                    )
                })
            })
            .or_else(|| text(session, &["account_id"]));
        let identity = claims.as_ref().and_then(|claims| {
            super::first_text(
                claims,
                &[
                    &["sub"],
                    &["email"],
                    &["https://api.openai.com/auth", "chatgpt_user_id"],
                    &["https://api.openai.com/auth", "user_id"],
                ],
            )
        });
        let email = claims.as_ref().and_then(|claims| text(claims, &["email"]));
        let organization = claims.as_ref().and_then(|claims| {
            super::first_text(
                claims,
                &[
                    &["https://api.openai.com/auth", "organization_id"],
                    &["https://api.openai.com/auth", "chatgpt_organization_id"],
                ],
            )
        });
        let workspace = organization
            .as_deref()
            .or(account_id.as_deref())
            .unwrap_or_default();
        let refresh = text(session, &["refresh_token"]);
        let identity = identity
            .as_deref()
            .or(email.as_deref())
            .or(account_id.as_deref())
            .or(refresh.as_deref())
            .unwrap_or(&access);
        let id = super::account_id(&[
            identity,
            account_id.as_deref().unwrap_or_default(),
            organization.as_deref().unwrap_or_default(),
        ]);
        let label = match (email.as_deref(), workspace.is_empty()) {
            (Some(email), false) => format!("{email} · {}", super::short_scope(workspace)),
            (Some(email), true) => email.to_owned(),
            (None, false) => format!("Codex workspace · {}", super::short_scope(workspace)),
            _ => format!("Local Codex sign-in · {}", super::short_scope(&id)),
        };
        let session = LocalSession::new(id, label, async move {
            let plan = claims.as_ref().and_then(|claims| {
                text(
                    claims,
                    &["https://api.openai.com/auth", "chatgpt_plan_type"],
                )
            });
            let label = email.or_else(|| plan.clone());
            let mut usage = fetch_usage(context, &access, account_id, label).await?;
            usage.plan = usage.plan.or(plan);
            Ok(usage)
        });
        Ok(vec![Ok(session)])
    }
}

fn window_label(block: &serde_json::Value, fallback: &str) -> String {
    let minutes = block
        .get("limit_window_seconds")
        .and_then(serde_json::Value::as_i64)
        .filter(|seconds| *seconds > 0)
        .and_then(|seconds| seconds.checked_add(59))
        .map(|seconds| seconds / 60);
    match minutes {
        Some(10_080) => "Wk".to_owned(),
        Some(minutes) if minutes % 1440 == 0 => format!("{}d", minutes / 1440),
        Some(minutes) if minutes % 60 == 0 => format!("{}h", minutes / 60),
        _ => fallback.to_owned(),
    }
}

/// Reads Codex quota windows in the specified `ChatGPT` account scope.
pub async fn fetch_usage(
    context: &ReaderContext<'_>,
    access: &str,
    account_id: Option<String>,
    label: Option<String>,
) -> Result<ProviderUsage, ReadError> {
    let mut headers = vec![bearer(access), ("accept", "application/json".to_owned())];
    if let Some(id) = account_id {
        headers.push(("ChatGPT-Account-Id", id));
    }
    let body = request_json(
        context.http,
        get_request("https://chatgpt.com/backend-api/wham/usage", headers),
    )
    .await?;
    let rate = body.get("rate_limit").unwrap_or(&serde_json::Value::Null);
    let windows = [("5h", "primary_window"), ("Wk", "secondary_window")]
        .into_iter()
        .map(|(fallback, key)| {
            let block = rate.get(key).unwrap_or(&serde_json::Value::Null);
            let label = window_label(block, fallback);
            let reset = time_at(block, &["reset_at"]).or_else(|| {
                block
                    .get("reset_after_seconds")
                    .and_then(serde_json::Value::as_i64)
                    .filter(|seconds| *seconds >= 0)
                    .and_then(|seconds| context.clock.unix_seconds().checked_add(seconds))
            });
            UsageWindow::new(
                label,
                number(block, &["used_percent"]).and_then(remaining_from_used),
                reset,
            )
        })
        .collect();
    let plan = text(&body, &["plan_type"]);
    Ok(ProviderUsage::new(label.or_else(|| plan.clone()), windows).with_plan(plan))
}
