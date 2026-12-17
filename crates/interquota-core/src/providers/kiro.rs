use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, first_number,
    first_text, get_request, text, time_at,
};
use crate::model::{AccountStatus, Provider, UsageWindow, bounded_percent};
use crate::ports::{ReadError, ReaderContext, request_json, token};

/// Local Kiro / AWS credential reader.
pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Kiro
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let db = context.locations.data.join("kiro-cli/data.sqlite3");
        let mut sessions = match context.files.read_kiro_tokens(&db) {
            Ok(tokens) => tokens
                .iter()
                .map(|raw| credentials(raw, None).map(|login| session(login, context)))
                .collect(),
            Err(error) => vec![Err(error)],
        };
        match ide_credentials(context) {
            Ok(Some(login)) => sessions.push(Ok(session(login, context))),
            Err(error) => sessions.push(Err(error)),
            Ok(None) => {}
        }
        sessions.sort_by_key(Result::is_err);
        Ok(sessions)
    }
}

fn ide_credentials(context: &ReaderContext<'_>) -> Result<Option<Login>, ReadError> {
    let path = context
        .locations
        .home
        .join(".aws/sso/cache/kiro-auth-token.json");
    let Some(raw) = context.files.read(&path)? else {
        return Ok(None);
    };
    let profile_path = context
        .locations
        .config
        .join("Kiro/User/globalStorage/kiro.kiroagent/profile.json");
    let profile = context
        .files
        .read(&profile_path)?
        .map(|bytes| {
            serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|_| {
                ReadError::new(AccountStatus::InvalidData, "Kiro profile has invalid JSON")
            })
        })
        .transpose()?;
    credentials(&raw, profile.as_ref()).map(Some)
}

type Login = (String, String, Option<i64>);

fn session<'a>((access, arn, expiry): Login, context: &'a ReaderContext<'a>) -> LocalSession<'a> {
    let label = super::jwt_claims(&access)
        .and_then(|claims| first_text(&claims, &[&["email"], &["preferred_username"]]))
        .unwrap_or_else(|| {
            format!(
                "Kiro profile {}",
                super::short_scope(arn.rsplit('/').next().unwrap_or(&arn))
            )
        });
    LocalSession::new(super::account_id(&[&arn]), label, async move {
        if expiry.is_some_and(|expiry| expiry <= context.clock.unix_seconds()) {
            return Err(ReadError::new(
                AccountStatus::Expired,
                "Kiro login has expired",
            ));
        }
        fetch_usage(context, &access, &arn).await
    })
}

fn credentials(raw: &[u8], profile: Option<&serde_json::Value>) -> Result<Login, ReadError> {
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
    let reset = next_reset(body, breakdown);
    let mut windows = vec![UsageWindow::new("Credits", percentage(total, used), reset)];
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
        let expiry = bonus
            .and_then(|item| first_time(item, &[&["expiryDate"], &["freeTrialExpiry"]]))
            .or(reset);
        windows.push(UsageWindow::new(
            "Bonus",
            percentage(bonus_total, bonus_used),
            expiry,
        ));
    }
    let label = first_text(body, &[&["userInfo", "email"], &["email"]]).or_else(|| {
        breakdown.and_then(|item| {
            first_text(item, &[&["displayName"], &["displayNamePlural"], &["type"]])
        })
    });
    ProviderUsage::new(label, windows).with_plan(plan_name(body))
}

fn plan_name(body: &serde_json::Value) -> Option<String> {
    first_text(
        body,
        &[
            &["planName"],
            &["currentPlanName"],
            &["subscriptionInfo", "subscriptionName"],
            &["subscriptionInfo", "subscriptionTitle"],
            &["usageBreakdowns", "planName"],
            &["plan", "name"],
        ],
    )
}

fn next_reset(body: &serde_json::Value, breakdown: Option<&serde_json::Value>) -> Option<i64> {
    first_time(
        body,
        &[
            &["nextDateReset"],
            &["resetAt"],
            &["resetTime"],
            &["resetOn"],
        ],
    )
    .or_else(|| {
        breakdown
            .and_then(|item| first_time(item, &[&["nextDateReset"], &["resetDate"], &["resetAt"]]))
    })
}

fn first_time(root: &serde_json::Value, paths: &[&[&str]]) -> Option<i64> {
    paths.iter().find_map(|path| time_at(root, path))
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

/// Reads Kiro limits for an authenticated AWS profile ARN.
pub async fn fetch_usage(
    context: &ReaderContext<'_>,
    access: &str,
    arn: &str,
) -> Result<ProviderUsage, ReadError> {
    let region = arn
        .split(':')
        .nth(3)
        .filter(|region| *region == "eu-central-1")
        .unwrap_or("us-east-1");
    let url = format!(
        "https://q.{region}.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn={}&resourceType=AGENTIC_REQUEST&isEmailRequired=true",
        urlencoding::encode(arn)
    );
    let body = request_json(context.http, get_request(&url, vec![bearer(access)])).await?;
    Ok(parse_usage(&body))
}
