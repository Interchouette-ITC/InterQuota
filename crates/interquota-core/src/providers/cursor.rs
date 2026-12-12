use super::{LocalProvider, ProviderUsage, at, first_number, get_request, jwt_claims, time_at};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, ReaderFuture, request_json, required_json, token};

pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Cursor
    }

    fn read<'a>(
        &'a self,
        context: &'a ReaderContext<'a>,
    ) -> ReaderFuture<'a, Result<ProviderUsage, ReadError>> {
        Box::pin(async move {
            let auth = required_json(
                context.files,
                &context.locations.config.join("cursor/auth.json"),
            )?;
            let access = token(auth.get("accessToken").or_else(|| auth.get("access_token")))?;
            let subject = jwt_claims(&access)
                .and_then(|claims| claims.get("sub")?.as_str().map(str::to_owned))
                .ok_or(ReadError::new(
                    AccountStatus::InvalidData,
                    "Cursor session has no subject",
                ))?;
            let user = subject.rsplit('|').next().unwrap_or(&subject);
            if !user.starts_with("user_") {
                return Err(ReadError::new(
                    AccountStatus::InvalidData,
                    "Cursor session has no user ID",
                ));
            }
            let cookie = format!("WorkosCursorSessionToken={user}%3A%3A{access}");
            let body = request_json(
                context.http,
                get_request(
                    "https://cursor.com/api/usage-summary",
                    vec![
                        ("cookie", cookie),
                        ("accept", "application/json".to_owned()),
                    ],
                ),
            )
            .await?;
            let plan = at(&body, &["individualUsage", "plan"])
                .or_else(|| at(&body, &["individual_usage", "plan"]))
                .or_else(|| body.get("planUsage"))
                .or_else(|| body.get("plan_usage"));
            let remaining = plan
                .and_then(|plan| {
                    first_number(plan, &[&["totalPercentUsed"], &["total_percent_used"]])
                })
                .and_then(remaining_from_used);
            let reset = time_at(&body, &["billingCycleEnd"])
                .or_else(|| time_at(&body, &["billing_cycle_end"]));
            Ok(ProviderUsage::new(
                None,
                vec![UsageWindow::new("Plan", remaining, reset)],
            ))
        })
    }
}
