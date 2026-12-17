//! `interquota://status/{provider}` resource body.

use interquota_core::Provider;
use interquota_core::query::account_usage;
use rmcp::ErrorData;

use crate::tools;

/// Serializes compact account usage for one provider slug as pretty JSON.
///
/// # Errors
/// Returns an MCP error when the provider is unknown, the database cannot be
/// opened, or serialization fails.
pub fn status_resource(slug: &str) -> Result<String, ErrorData> {
    let provider = Provider::from_slug(slug)
        .ok_or_else(|| ErrorData::invalid_params(format!("Unknown provider `{slug}`"), None))?;
    let store = tools::open_store().map_err(|result| {
        let message = result
            .structured_content
            .as_ref()
            .and_then(|value| value["errors"][0]["message"].as_str())
            .unwrap_or("Could not open the account database")
            .to_owned();
        ErrorData::internal_error(message, None)
    })?;
    let now = jiff::Timestamp::now().as_second();
    let rows = account_usage(&store, Some(provider), None, now)
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
    serde_json::to_string_pretty(&rows)
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))
}
