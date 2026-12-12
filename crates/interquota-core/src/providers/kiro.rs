use super::{
    LocalProvider, ProviderUsage, at, bearer, first_number, first_text, get_request, text, time_at,
};
use crate::model::{AccountStatus, Provider, UsageWindow, bounded_percent};
use crate::ports::{ReadError, ReaderContext, ReaderFuture, request_json, token};

pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Kiro
    }

    fn read<'a>(
        &'a self,
        context: &'a ReaderContext<'a>,
    ) -> ReaderFuture<'a, Result<ProviderUsage, ReadError>> {
        Box::pin(async move {
            let db = context.locations.data.join("kiro-cli/data.sqlite3");
            let cli = context
                .files
                .read_kiro_token(&db)
                .and_then(|raw| raw.map(|bytes| credentials(&bytes, None)).transpose());
            let (access, arn, expiry) = match cli {
                Ok(Some(login)) => login,
                other => {
                    let path = context
                        .locations
                        .home
                        .join(".aws/sso/cache/kiro-auth-token.json");
                    let raw = context.files.read(&path)?.ok_or_else(|| {
                        other.err().unwrap_or(ReadError::new(
                            AccountStatus::Missing,
                            "Kiro login is absent",
                        ))
                    })?;
                    let profile_path = context
                        .locations
                        .config
                        .join("Kiro/User/globalStorage/kiro.kiroagent/profile.json");
                    let profile = context
                        .files
                        .read(&profile_path)?
                        .map(|bytes| {
                            serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|_| {
                                ReadError::new(
                                    AccountStatus::InvalidData,
                                    "Kiro profile has invalid JSON",
                                )
                            })
                        })
                        .transpose()?;
                    credentials(&raw, profile.as_ref())?
                }
            };
            if expiry.is_some_and(|expiry| expiry <= context.clock.unix_seconds()) {
                return Err(ReadError::new(
                    AccountStatus::Expired,
                    "Kiro login has expired",
                ));
            }
            let region = arn
                .split(':')
                .nth(3)
                .filter(|region| *region == "eu-central-1")
                .unwrap_or("us-east-1");
            let url = format!(
                "https://q.{region}.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn={}&resourceType=AGENTIC_REQUEST&isEmailRequired=true",
                urlencoding::encode(&arn)
            );
            let body = request_json(context.http, get_request(&url, vec![bearer(&access)])).await?;
            Ok(parse_usage(&body))
        })
    }
}

fn credentials(
    raw: &[u8],
    profile: Option<&serde_json::Value>,
) -> Result<(String, String, Option<i64>), ReadError> {
    let auth: serde_json::Value = serde_json::from_slice(raw)
        .map_err(|_| ReadError::new(AccountStatus::InvalidData, "Kiro login has invalid JSON"))?;
    let access = token(auth.get("accessToken").or_else(|| auth.get("access_token")))?;
    let arn = profile
        .and_then(|profile| first_text(profile, &[&["arn"], &["profileArn"]]))
        .or_else(|| first_text(&auth, &[&["profileArn"], &["profile_arn"], &["arn"]]))
        .ok_or(ReadError::new(
            AccountStatus::InvalidData,
            "Kiro profile ARN is absent",
        ))?;
    let expiry = time_at(&auth, &["expiresAt"]).or_else(|| time_at(&auth, &["expires_at"]));
    Ok((access, arn, expiry))
}

fn parse_usage(body: &serde_json::Value) -> ProviderUsage {
    let breakdown = at(body, &["usageBreakdownList"])
        .and_then(serde_json::Value::as_array)
        .or_else(|| at(body, &["usageBreakdowns"]).and_then(serde_json::Value::as_array))
        .and_then(|items| {
            items
                .iter()
                .find(|item| {
                    text(item, &["type"]).is_some_and(|kind| kind.eq_ignore_ascii_case("credit"))
                })
                .or_else(|| items.first())
        });
    let total = first_number(
        body,
        &[
            &["estimatedUsage", "total"],
            &["usageBreakdowns", "plan", "totalCredits"],
        ],
    )
    .or_else(|| {
        breakdown.and_then(|item| {
            first_number(
                item,
                &[
                    &["usageLimitWithPrecision"],
                    &["usageLimit"],
                    &["limit"],
                    &["total"],
                    &["totalCredits"],
                ],
            )
        })
    });
    let used = first_number(
        body,
        &[
            &["estimatedUsage", "used"],
            &["usageBreakdowns", "plan", "usedCredits"],
        ],
    )
    .or_else(|| {
        breakdown.and_then(|item| {
            first_number(
                item,
                &[
                    &["currentUsageWithPrecision"],
                    &["currentUsage"],
                    &["used"],
                    &["usedCredits"],
                ],
            )
        })
    });
    let mut windows = vec![UsageWindow::new("Credits", percentage(total, used), None)];
    let bonus = breakdown.and_then(|item| {
        item.get("freeTrialUsage")
            .or_else(|| item.get("freeTrialInfo"))
    });
    let bonus_total = bonus
        .and_then(|item| {
            first_number(
                item,
                &[
                    &["usageLimitWithPrecision"],
                    &["usageLimit"],
                    &["limit"],
                    &["total"],
                ],
            )
        })
        .or_else(|| first_number(body, &[&["bonusCredits", "total"], &["bonus", "total"]]));
    let bonus_used = bonus
        .and_then(|item| {
            first_number(
                item,
                &[&["currentUsageWithPrecision"], &["currentUsage"], &["used"]],
            )
        })
        .or_else(|| first_number(body, &[&["bonusCredits", "used"], &["bonus", "used"]]));
    if bonus_total.is_some_and(|value| value > 0.0) {
        windows.push(UsageWindow::new(
            "Bonus",
            percentage(bonus_total, bonus_used),
            None,
        ));
    }
    let label = breakdown
        .and_then(|item| first_text(item, &[&["displayName"], &["displayNamePlural"], &["type"]]));
    ProviderUsage::new(label, windows)
}

fn percentage(total: Option<f64>, used: Option<f64>) -> Option<u8> {
    let total = total.filter(|total| *total > 0.0)?;
    let used = used.unwrap_or(0.0).max(0.0);
    let used_percent = used / total * 100.0;
    bounded_percent(100.0 - used_percent)
}

#[cfg(test)]
#[path = "../../tests/support/kiro.rs"]
mod tests;
