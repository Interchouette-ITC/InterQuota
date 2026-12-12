use super::{LocalProvider, ProviderUsage, at, bearer, first_number, get_request, text, timestamp};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, ReaderFuture, request_json, required_json, token};

pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Grok
    }

    fn read<'a>(
        &'a self,
        context: &'a ReaderContext<'a>,
    ) -> ReaderFuture<'a, Result<ProviderUsage, ReadError>> {
        Box::pin(async move {
            let auth = required_json(context.files, &context.locations.grok.join("auth.json"))?;
            let entries = auth.as_object().ok_or(ReadError::new(
                AccountStatus::InvalidData,
                "Grok login has an invalid shape",
            ))?;
            let selected = entries
                .values()
                .filter_map(|entry| {
                    let access = token(entry.get("key")).ok()?;
                    let expiry = entry.get("expires_at").and_then(timestamp);
                    let active = expiry.is_none_or(|value| value > context.clock.unix_seconds());
                    Some((
                        active,
                        expiry.unwrap_or(i64::MAX),
                        access,
                        text(entry, &["email"]),
                    ))
                })
                .max_by_key(|(active, expiry, _, _)| (*active, *expiry))
                .ok_or(ReadError::new(
                    AccountStatus::Missing,
                    "Grok login has no token",
                ))?;
            if !selected.0 {
                return Err(ReadError::new(
                    AccountStatus::Expired,
                    "Grok login has expired",
                ));
            }
            let body = request_json(
                context.http,
                get_request(
                    "https://cli-chat-proxy.grok.com/v1/billing",
                    vec![bearer(&selected.2)],
                ),
            )
            .await?;
            let config = body.get("config").unwrap_or(&serde_json::Value::Null);
            let direct = first_number(config, &[&["creditUsagePercent"]]);
            let product = at(config, &["productUsage"])
                .and_then(serde_json::Value::as_array)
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
            let mut result = ProviderUsage::new(
                selected.3.or_else(|| {
                    text(config, &["subscriptionTier"]).map(|tier| humanize_tier(&tier))
                }),
                vec![UsageWindow::new(
                    "Credit",
                    used.and_then(remaining_from_used),
                    reset,
                )],
            );
            if used.is_none() && limit.is_some_and(|value| value <= 0.0) {
                result.note = Some("No credit allocation".to_owned());
            }

            Ok(result)
        })
    }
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
