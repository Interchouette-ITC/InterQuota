//! Robot envelope helpers for CLI JSON output.

use serde::Serialize;
use serde_json::Value;

use crate::error::CliError;

/// Serializes a value for inclusion in a robot envelope.
///
/// # Errors
/// Returns an error when serialization fails.
#[allow(dead_code)]
pub fn envelope_value(data: impl Serialize) -> Result<Value, CliError> {
    serde_json::to_value(data).map_err(|error| {
        CliError::general("serialize", format!("Could not serialize data: {error}"))
    })
}
