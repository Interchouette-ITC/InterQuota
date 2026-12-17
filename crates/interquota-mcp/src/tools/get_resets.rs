//! `get_resets` tool.

use rmcp::model::CallToolResult;
use serde_json::json;

use super::{open_store, parse_provider, tool_error, tool_ok};
use interquota_core::query::account_usage;

/// Returns reset times derived from the latest usage windows.
///
/// # Parameters
/// - `provider`: optional provider slug filter.
/// - `account`: optional account id filter.
///
/// Envelope `data.resets` lists each account with per-window `resetsAt`,
/// `resetsInSeconds`, and `resetDescription`.
///
/// # Errors
/// Returns a structured tool error when filters are invalid or storage fails.
#[must_use]
pub fn run(provider: Option<&str>, account: Option<&str>) -> CallToolResult {
    let provider = match parse_provider(provider) {
        Ok(provider) => provider,
        Err(error) => return error,
    };
    let store = match open_store() {
        Ok(store) => store,
        Err(error) => return error,
    };
    let now = jiff::Timestamp::now().as_second();
    match account_usage(&store, provider, account, now) {
        Ok(rows) => {
            let resets: Vec<_> = rows
                .into_iter()
                .map(|row| {
                    json!({
                        "provider": row.provider,
                        "accountId": row.account_id,
                        "account": row.account,
                        "windows": row.windows.into_iter().map(|window| json!({
                            "label": window.label,
                            "title": window.title,
                            "resetsAt": window.resets_at,
                            "resetsInSeconds": window.resets_in_seconds,
                            "resetDescription": window.reset_description,
                        })).collect::<Vec<_>>(),
                        "freshness": row.freshness,
                    })
                })
                .collect();
            tool_ok("get_resets", json!({ "resets": resets }))
        }
        Err(error) => tool_error("resets", error.to_string(), Vec::new()),
    }
}
