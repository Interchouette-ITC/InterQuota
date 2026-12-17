//! MCP resources for provider lists and per-provider status.
//!
//! - `interquota://providers` - JSON capability list
//! - `interquota://status/{provider}` - compact usage for one slug

mod providers;
mod status;

use rmcp::ErrorData;
use rmcp::model::{Resource, ResourceContents};

pub use providers::providers_resource;
pub use status::status_resource;

const PROVIDERS_URI: &str = "interquota://providers";
const STATUS_PREFIX: &str = "interquota://status/";

/// Lists static and templated resources advertised by the server.
#[must_use]
pub fn list() -> Vec<Resource> {
    vec![
        Resource::new(PROVIDERS_URI, "providers")
            .with_title("InterQuota providers")
            .with_description("Capability list for every supported provider.")
            .with_mime_type("application/json"),
        Resource::new("interquota://status/{provider}", "provider-status")
            .with_title("InterQuota provider status")
            .with_description("Compact usage status for one provider slug.")
            .with_mime_type("application/json"),
    ]
}

/// Reads a resource by URI.
///
/// # Errors
/// Returns an MCP error when the URI is unknown or reading fails.
pub fn read(uri: &str) -> Result<Vec<ResourceContents>, ErrorData> {
    if uri == PROVIDERS_URI {
        return Ok(vec![
            ResourceContents::text(providers_resource(), PROVIDERS_URI)
                .with_mime_type("application/json"),
        ]);
    }
    if let Some(slug) = uri.strip_prefix(STATUS_PREFIX) {
        let body = status_resource(slug)?;
        return Ok(vec![
            ResourceContents::text(body, uri).with_mime_type("application/json"),
        ]);
    }
    Err(ErrorData::resource_not_found(
        format!("Unknown resource `{uri}`"),
        None,
    ))
}
