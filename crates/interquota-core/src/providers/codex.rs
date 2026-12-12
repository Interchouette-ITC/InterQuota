use super::{LocalProvider, ProviderUsage, bearer, get_request, jwt_claims, number, text, time_at};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, ReaderFuture, request_json, required_json, token};

pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn read<'a>(
        &'a self,
        context: &'a ReaderContext<'a>,
    ) -> ReaderFuture<'a, Result<ProviderUsage, ReadError>> {
        Box::pin(async move {
            let auth = required_json(context.files, &context.locations.codex.join("auth.json"))?;
            let session = auth.get("tokens").ok_or_else(|| {
                if text(&auth, &["OPENAI_API_KEY"]).is_some() {
                    ReadError::new(
                        AccountStatus::Missing,
                        "Codex API-key login has no usage window",
                    )
                } else {
                    ReadError::new(
                        AccountStatus::InvalidData,
                        "Codex OAuth credentials are missing",
                    )
                }
            })?;
            let access = token(session.get("access_token"))?;
            let claims = text(session, &["id_token"]).and_then(|id| jwt_claims(&id));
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
            let mut headers = vec![bearer(&access), ("accept", "application/json".to_owned())];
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
            let label = claims
                .as_ref()
                .and_then(|claims| {
                    text(
                        claims,
                        &["https://api.openai.com/auth", "chatgpt_plan_type"],
                    )
                })
                .or_else(|| text(&body, &["plan_type"]));
            Ok(ProviderUsage::new(label, windows))
        })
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
