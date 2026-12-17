//! `interquota://providers` resource body.

use interquota_core::query::list_providers;

/// Serializes the provider capability list as pretty JSON.
///
/// On serialization failure returns `[]` so the resource read still succeeds.
#[must_use]
pub fn providers_resource() -> String {
    serde_json::to_string_pretty(&list_providers()).unwrap_or_else(|_| "[]".to_owned())
}
