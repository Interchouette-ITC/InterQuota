//! Tool handlers shared by the MCP server.
//!
//! Each tool returns a structured [`rmcp::model::CallToolResult`] whose JSON
//! body is an [`interquota_core::robot::RobotEnvelope`] (`schemaVersion`
//! `interquota.v1`).

mod get_history;
mod get_resets;
mod get_usage;
mod list_accounts;
mod list_providers;
mod usage_status;

use interquota_core::Provider;
use interquota_core::paths;
use interquota_core::robot::{RobotEnvelope, RobotError, Runtime, SCHEMA_VERSION};
use interquota_core::store::SqliteStore;
use rmcp::model::CallToolResult;
use serde_json::{Value, json};

pub use get_history::run as get_history;
pub use get_resets::run as get_resets;
pub use get_usage::run as get_usage;
pub use list_accounts::run as list_accounts;
pub use list_providers::run as list_providers;
pub use usage_status::run as usage_status;

/// Opens the shared account database at [`paths::database_path`].
///
/// # Errors
/// Returns a structured tool error when the path cannot be resolved or the
/// database cannot be opened.
#[allow(
    clippy::result_large_err,
    reason = "rmcp CallToolResult is the protocol error type"
)]
pub fn open_store() -> Result<SqliteStore, CallToolResult> {
    let path = paths::database_path().map_err(|error| {
        tool_error(
            "database_path",
            error.to_string(),
            vec!["Set INTERQUOTA_HOME or INTERQUOTA_DATABASE.".to_owned()],
        )
    })?;
    SqliteStore::open(&path).map_err(|error| {
        tool_error(
            "database_open",
            format!("Could not open the account database: {error}"),
            Vec::new(),
        )
    })
}

/// Parses an optional provider slug into an [`interquota_core::Provider`].
///
/// `None` means "all providers". An empty or unknown slug becomes a tool error.
///
/// # Errors
/// Returns a structured tool error when the slug is unknown.
///
/// # Examples
///
/// ```
/// use interquota_mcp::tools::parse_provider;
/// assert!(parse_provider(None).unwrap().is_none());
/// assert_eq!(
///     parse_provider(Some("claude")).unwrap().unwrap().slug(),
///     "claude"
/// );
/// assert!(parse_provider(Some("not-a-provider")).is_err());
/// ```
#[allow(
    clippy::result_large_err,
    reason = "rmcp CallToolResult is the protocol error type"
)]
pub fn parse_provider(slug: Option<&str>) -> Result<Option<Provider>, CallToolResult> {
    slug.map_or(Ok(None), |slug| {
        Provider::from_slug(slug).map(Some).ok_or_else(|| {
            tool_error(
                "unknown_provider",
                format!("Unknown provider `{slug}`"),
                vec!["Call list_providers for valid slugs.".to_owned()],
            )
        })
    })
}

/// Builds a successful structured tool result.
///
/// `command` becomes the envelope `command` field; `data` is the payload.
#[must_use]
pub fn tool_ok(command: &str, data: Value) -> CallToolResult {
    let envelope = RobotEnvelope::new(
        command,
        data,
        Vec::new(),
        Runtime::Mcp,
        "json",
        jiff::Timestamp::now().to_string(),
    );
    let value = serde_json::to_value(envelope).unwrap_or_else(|_| {
        json!({
            "schemaVersion": SCHEMA_VERSION,
            "command": command,
            "data": null,
            "errors": [],
            "meta": { "format": "json", "runtime": "mcp" },
            "generatedAt": jiff::Timestamp::now().to_string(),
        })
    });
    CallToolResult::structured(value)
}

/// Builds a tool-level error with structured content.
///
/// `code` is a stable machine-readable error code; `suggestions` list recovery
/// steps for agents.
#[must_use]
pub fn tool_error(
    code: impl Into<String>,
    message: impl Into<String>,
    suggestions: Vec<String>,
) -> CallToolResult {
    let error = RobotError {
        error_code: code.into(),
        message: message.into(),
        suggestions,
    };
    let envelope = RobotEnvelope::new(
        "error",
        Value::Null,
        vec![error],
        Runtime::Mcp,
        "json",
        jiff::Timestamp::now().to_string(),
    );
    let value = serde_json::to_value(envelope).unwrap_or_else(|_| json!({ "error": true }));
    CallToolResult::structured_error(value)
}
