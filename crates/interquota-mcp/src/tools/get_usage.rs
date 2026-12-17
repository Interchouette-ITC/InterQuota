//! `get_usage` tool.

use rmcp::model::CallToolResult;
use serde_json::json;

use super::{open_store, parse_provider, tool_error, tool_ok};
use interquota_core::query::account_usage;

/// Returns latest usage windows for matching accounts.
///
/// # Parameters
/// - `provider`: optional provider slug filter.
/// - `account`: optional account id filter.
///
/// Envelope `data.accounts` holds one row per matching account with windows,
/// freshness, and health.
///
/// # Errors
/// Returns a structured tool error when filters are invalid, storage fails, or
/// the query fails.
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
        Ok(rows) => tool_ok("get_usage", json!({ "accounts": rows })),
        Err(error) => tool_error("usage", error.to_string(), Vec::new()),
    }
}
