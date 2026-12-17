//! Compact `usage_status` tool for agents.

use rmcp::model::CallToolResult;
use serde_json::json;

use super::{open_store, parse_provider, tool_error, tool_ok};
use interquota_core::query::account_usage;
use interquota_core::robot::Health;

/// Returns a compact health summary across accounts.
///
/// # Parameters
/// - `provider`: optional provider slug filter.
///
/// Envelope `data` includes overall `health`, `worstUsedPercent`, and a
/// per-account `providers` array with window percentages and freshness.
///
/// # Errors
/// Returns a structured tool error when the slug is unknown or storage fails.
#[must_use]
pub fn run(provider: Option<&str>) -> CallToolResult {
    let provider = match parse_provider(provider) {
        Ok(provider) => provider,
        Err(error) => return error,
    };
    let store = match open_store() {
        Ok(store) => store,
        Err(error) => return error,
    };
    let now = jiff::Timestamp::now().as_second();
    let rows = match account_usage(&store, provider, None, now) {
        Ok(rows) => rows,
        Err(error) => return tool_error("usage_status", error.to_string(), Vec::new()),
    };
    let worst_used = rows
        .iter()
        .filter_map(|row| row.worst_used_percent)
        .fold(None, |acc: Option<f64>, value| {
            Some(acc.map_or(value, |previous| previous.max(value)))
        });
    let health = rows
        .iter()
        .map(|row| row.health)
        .max_by_key(|health| match health {
            Health::Exhausted => 5,
            Health::Blocked => 4,
            Health::Critical => 3,
            Health::Warning => 2,
            Health::Unknown => 1,
            Health::Ok => 0,
        })
        .unwrap_or(Health::Unknown);
    let providers: Vec<_> = rows
        .iter()
        .map(|row| {
            json!({
                "provider": row.provider,
                "accountId": row.account_id,
                "account": row.account,
                "health": row.health,
                "worstUsedPercent": row.worst_used_percent,
                "windows": row.windows.iter().map(|window| json!({
                    "title": window.title,
                    "usedPercent": window.used_percent,
                    "remainingPercent": window.remaining_percent,
                    "resetsInSeconds": window.resets_in_seconds,
                })).collect::<Vec<_>>(),
                "freshness": row.freshness,
            })
        })
        .collect();
    tool_ok(
        "usage_status",
        json!({
            "health": health,
            "worstUsedPercent": worst_used,
            "providers": providers,
        }),
    )
}
