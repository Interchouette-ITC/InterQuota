//! `list_providers` tool.

use interquota_core::query::list_providers;
use rmcp::model::CallToolResult;
use serde_json::json;

use super::tool_ok;

/// Lists provider capabilities.
#[must_use]
pub fn run() -> CallToolResult {
    let providers = list_providers();
    tool_ok("list_providers", json!({ "providers": providers }))
}
