//! `list_accounts` tool.

use rmcp::model::CallToolResult;
use serde_json::json;

use super::{open_store, parse_provider, tool_error, tool_ok};
use interquota_core::query::list_accounts_for;

/// Lists saved accounts, optionally filtered by provider slug.
///
/// # Parameters
/// - `provider`: optional provider slug; `None` lists every account.
///
/// # Errors
/// Returns a structured tool error when the slug is unknown or the database
/// cannot be opened.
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
    match list_accounts_for(&store, provider) {
        Ok(accounts) => tool_ok("list_accounts", json!({ "accounts": accounts })),
        Err(error) => tool_error("accounts", error.to_string(), Vec::new()),
    }
}
