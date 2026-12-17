//! MCP subcommand forwarding to the shared server library.

use crate::args::McpTransport;
use crate::error::CliError;
use crate::exit::Code;

/// Runs the MCP server using the selected transport.
///
/// # Errors
/// Returns an error when the server fails to start.
pub async fn run(transport: McpTransport) -> Result<Code, CliError> {
    match transport {
        McpTransport::Stdio => interquota_mcp::run_stdio()
            .await
            .map_err(|error| CliError::general("mcp", error.to_string()))?,
        McpTransport::Http => interquota_mcp::run_http_from_env()
            .await
            .map_err(|error| CliError::general("mcp", error.to_string()))?,
    }
    Ok(Code::Success)
}
