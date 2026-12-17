use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, get_request, number,
    time_at,
};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_ratio};
use crate::ports::{ReadError, ReaderContext, request_json, required_json};
use num_traits::ToPrimitive;

/// Local Kimi Code credential reader.
pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Kimi
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let path = context.locations.kimi.join("credentials/kimi-code.json");
        let auth = required_json(context.files, &path)?;
        let access = auth
            .get("access_token")
            .and_then(serde_json::Value::as_str)
            .ok_or(ReadError::new(
                AccountStatus::InvalidData,
                "Kimi login has no access token",
            ))?
            .trim();
        let expiry = auth
            .get("expires_at")
            .and_then(serde_json::Value::as_f64)
            .filter(|value| value.is_finite())
            .ok_or(ReadError::new(
                AccountStatus::InvalidData,
                "Kimi login has invalid expiry",
            ))?;
        if access.is_empty() {
            return Err(ReadError::new(
                AccountStatus::Missing,
                "Kimi Code is signed out",
            ));
        }
        let access = access.to_owned();
        let claims = super::jwt_claims(&access);
        let email = super::text(&auth, &["email"]).or_else(|| {
            claims
                .as_ref()
                .and_then(|claim| super::text(claim, &["email"]))
        });
        let subject = claims
            .as_ref()
            .and_then(|claim| super::text(claim, &["sub"]));
        let refresh = super::text(&auth, &["refresh_token"]);
        let identity = subject
            .as_deref()
            .or(email.as_deref())
            .or(refresh.as_deref())
            .unwrap_or(&access);
        let id = super::account_id(&[identity]);
        let label =
            email.unwrap_or_else(|| format!("Local Kimi sign-in · {}", super::short_scope(&id)));
        let session = LocalSession::new(id, label, async move {
            if expiry <= 0.0 {
                return Err(ReadError::new(
                    AccountStatus::InvalidData,
                    "Kimi login has invalid expiry",
                ));
            }
            let now = context.clock.unix_seconds().to_f64().ok_or(ReadError::new(
                AccountStatus::Unavailable,
                "current time cannot be represented",
            ))?;
            if expiry <= now {
                return Err(ReadError::new(
                    AccountStatus::Expired,
                    "Kimi login has expired",
                ));
            }
            let body = request_json(
                context.http,
                get_request(
                    "https://api.kimi.com/coding/v1/usages",
                    vec![bearer(&access)],
                ),
            )
            .await?;
            let windows = [
                ("limit_5h", "5h"),
                ("limit_7d", "Wk"),
                ("limit_month_total", "Mo"),
                ("limit_month_code", "Code"),
            ]
            .into_iter()
            .filter_map(|(key, label)| {
                let item = at(&body, &["usages", key])?;
                let remaining = number(item, &["used_ratio"]).and_then(remaining_from_ratio)?;
                Some(UsageWindow::new(
                    label,
                    Some(remaining),
                    time_at(item, &["reset_time"]),
                ))
            })
            .collect::<Vec<_>>();
            let mut usage = ProviderUsage::new(None, windows);
            if usage.windows.is_empty() {
                usage.note = Some("No usage data".to_owned());
            }
            Ok(usage)
        });
        Ok(vec![Ok(session)])
    }
}
