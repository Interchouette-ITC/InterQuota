//! `list_providers` tool.

use interquota_core::query::list_providers;
use rmcp::model::CallToolResult;
use serde_json::json;

use super::tool_ok;

/// Lists provider capabilities (slug, local import, Connect support).
///
/// Returns a robot envelope whose `data.providers` array matches the CLI
/// `providers list --format json` payload shape.
#[must_use]
pub fn run() -> CallToolResult {
    let providers = list_providers();
    tool_ok("list_providers", json!({ "providers": providers }))
}
