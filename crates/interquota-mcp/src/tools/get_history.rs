//! `get_history` tool.

use rmcp::model::CallToolResult;
use serde_json::json;

use super::{open_store, tool_error, tool_ok};
use interquota_core::query::history;

/// Returns bounded usage history for one provider account.
///
/// # Parameters
/// - `provider`: required provider slug.
/// - `account`: required account id.
/// - `limit`: maximum readings; clamped to `1..=200`.
///
/// Envelope `data` includes `provider`, `accountId`, and `readings`.
///
/// # Errors
/// Returns a structured tool error when the slug is unknown, storage fails, or
/// the history query fails.
#[must_use]
pub fn run(provider: &str, account: &str, limit: u32) -> CallToolResult {
    let Some(provider) = interquota_core::Provider::from_slug(provider) else {
        return tool_error(
            "unknown_provider",
            format!("Unknown provider `{provider}`"),
            vec!["Call list_providers for valid slugs.".to_owned()],
        );
    };
    let store = match open_store() {
        Ok(store) => store,
        Err(error) => return error,
    };
    let limit = limit.clamp(1, 200);
    match history(&store, provider, account, limit) {
        Ok(readings) => tool_ok(
            "get_history",
            json!({
                "provider": provider.slug(),
                "accountId": account,
                "readings": readings,
            }),
        ),
        Err(error) => tool_error("history", error.to_string(), Vec::new()),
    }
}
