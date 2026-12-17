use serde_json::Value;

use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, first_number,
    get_request, text, timestamp,
};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, request_json, required_json, token};

/// Local Grok / xAI auth reader.
pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Grok
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let auth = required_json(context.files, &context.locations.grok.join("auth.json"))?;
        let entries = auth.as_object().ok_or(ReadError::new(
            AccountStatus::InvalidData,
            "Grok login has an invalid shape",
        ))?;
        let now = context.clock.unix_seconds();
        let mut entries: Vec<_> = entries.iter().collect();
        entries.sort_by_key(|(_, entry)| {
            let time = entry
                .get("expires_at")
                .and_then(timestamp)
                .unwrap_or(i64::MAX);
            std::cmp::Reverse((token(entry.get("key")).is_ok(), time > now, time))
        });
        Ok(entries
            .into_iter()
            .map(|(issuer, entry)| {
                let access = token(entry.get("key")).map_err(|_| {
                    ReadError::new(AccountStatus::Missing, "Grok login has no token")
                })?;
                let claims = super::jwt_claims(&access);
                let email = text(entry, &["email"])
                    .or_else(|| claims.as_ref().and_then(|claims| text(claims, &["email"])));
                let user = text(entry, &["principal_id"])
                    .or_else(|| claims.as_ref().and_then(|claims| text(claims, &["sub"])));
                let team = text(entry, &["team_id"]).or_else(|| {
                    claims
                        .as_ref()
                        .and_then(|claims| text(claims, &["team_id"]))
                });
                let refresh = text(entry, &["refresh_token"]);
                let id = user.as_deref().or(email.as_deref()).map_or_else(
                    || super::account_id(&[issuer, refresh.as_deref().unwrap_or(&access)]),
                    |identity| super::account_id(&[identity, team.as_deref().unwrap_or_default()]),
                );
                let label = email
                    .clone()
                    .or_else(|| text(entry, &["first_name"]))
                    .unwrap_or_else(|| format!("Local Grok sign-in · {}", super::short_scope(&id)));
                let label = match &team {
                    Some(team) => format!("{label} · {}", super::short_scope(team)),
                    None => label,
                };
                let expiry = entry.get("expires_at").and_then(timestamp);
                Ok(LocalSession::new(id, label, async move {
                    if expiry.is_some_and(|time| time <= now) {
                        return Err(ReadError::new(
                            AccountStatus::Expired,
                            "Grok login has expired",
                        ));
                    }
                    fetch_usage(context, &access, email).await
                }))
            })
            .collect())
    }
}

/// Reads the Grok billing usage endpoint for a single credential.
pub async fn fetch_usage(
    context: &ReaderContext<'_>,
    access: &str,
    label: Option<String>,
) -> Result<ProviderUsage, ReadError> {
    let body = request_json(
        context.http,
        get_request(
            "https://cli-chat-proxy.grok.com/v1/billing",
            vec![bearer(access)],
        ),
    )
    .await?;
    let config = body.get("config").unwrap_or(&Value::Null);
    let mut usage = credit_usage(config, label, false);
    let needs_quota = usage.windows[0].remaining_percent.is_none();
    if needs_quota || usage.plan.is_none() {
        // The credits view can include quota or a tier absent from legacy billing.
        let credits = request_json(
            context.http,
            get_request(
                "https://cli-chat-proxy.grok.com/v1/billing?format=credits",
                vec![bearer(access)],
            ),
        )
        .await;
        match credits {
            Ok(body) => {
                if let Some(config) = body.get("config") {
                    let mut credits = credit_usage(config, usage.label.clone(), true);
                    if needs_quota && credits.windows[0].remaining_percent.is_some() {
                        credits.plan = credits.plan.or(usage.plan);
                        usage = credits;
                    } else {
                        usage.plan = usage.plan.or(credits.plan);
                    }
                }
            }
            Err(error) if needs_quota => return Err(error),
            Err(error) => log::debug!("Grok credits billing profile unavailable: {error}"),
        }
    }
    if usage.plan.is_none() {
        usage.plan = subscription_plan(context, access).await;
    }
    Ok(usage)
}

async fn subscription_plan(context: &ReaderContext<'_>, access: &str) -> Option<String> {
    let request = get_request(
        "https://grok.com/rest/subscriptions",
        vec![bearer(access), ("accept", "application/json".to_owned())],
    );
    let body = match request_json(context.http, request).await {
        Ok(body) => body,
        Err(error) => {
            log::warn!("Grok subscriptions unavailable; keeping quota data: {error}");
            return None;
        }
    };
    let subscriptions = body.get("subscriptions")?.as_array()?;
    let active: Vec<_> = subscriptions
        .iter()
        .filter(|item| {
            matches!(
                item.get("status").and_then(Value::as_str),
                Some("ACTIVE" | "SUBSCRIPTION_STATUS_ACTIVE")
            )
        })
        .collect();
    if active.is_empty() {
        return Some("Free".to_owned());
    }
    active
        .into_iter()
        .find_map(|item| text(item, &["tier"]))
        .map(|tier| humanize_tier(&tier))
}

fn credit_usage(config: &Value, label: Option<String>, credits_view: bool) -> ProviderUsage {
    let direct = first_number(config, &[&["creditUsagePercent"]]);
    let product = at(config, &["productUsage"])
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .filter_map(|item| first_number(item, &[&["usagePercent"]]))
                .max_by(f64::total_cmp)
        });
    let limit = first_number(config, &[&["monthlyLimit", "val"]]);
    let spent = first_number(config, &[&["used", "val"]]);
    let used = direct.or(product).or_else(|| {
        limit
            .zip(spent)
            .filter(|(limit, _)| *limit > 0.0)
            .map(|(limit, spent)| spent / limit * 100.0)
    });
    let reset = at(config, &["currentPeriod", "end"])
        .and_then(timestamp)
        .or_else(|| config.get("billingPeriodEnd").and_then(timestamp));
    let window_label = if credits_view
        && at(config, &["currentPeriod", "type"]).and_then(Value::as_str)
            == Some("USAGE_PERIOD_TYPE_WEEKLY")
    {
        "Weekly"
    } else {
        "Credit"
    };
    let plan = text(config, &["subscriptionTier"]).map(|tier| humanize_tier(&tier));
    let mut result = ProviderUsage::new(
        label.or_else(|| plan.clone()),
        vec![UsageWindow::new(
            window_label,
            used.and_then(remaining_from_used),
            reset,
        )],
    )
    .with_plan(plan);
    if used.is_none() && limit.is_some_and(|value| value <= 0.0) {
        result.note = Some("No credit allocation".to_owned());
    }

    result
}

fn humanize_tier(tier: &str) -> String {
    let name = tier.trim().trim_start_matches("SUBSCRIPTION_TIER_");
    if name.is_empty() {
        return tier.trim().to_owned();
    }
    name.split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            if word == "X" {
                return "X".to_owned();
            }
            let mut letters = word.to_ascii_lowercase();
            if let Some(first) = letters.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            letters
        })
        .collect::<Vec<_>>()
        .join(" ")
}
