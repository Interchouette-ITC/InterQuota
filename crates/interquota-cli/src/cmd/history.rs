//! History command.

use crate::app;
use crate::args::OutputFormat;
use crate::error::CliError;
use crate::exit::Code;
use crate::output::{self, RenderOpts};
use interquota_core::query::history;

/// Shows bounded usage history for one account.
///
/// # Errors
/// Returns an error when filters are incomplete or storage fails.
pub fn run(
    provider: Option<String>,
    account: Option<String>,
    limit: u32,
    opts: RenderOpts,
) -> Result<Code, CliError> {
    let provider = provider.ok_or_else(|| {
        CliError::config("missing_provider", "Provide --provider with history")
            .suggest("Example: interquota history --provider cursor --account <id>")
    })?;
    let account = account.ok_or_else(|| {
        CliError::config("missing_account", "Provide --account with history")
            .suggest("Example: interquota history --provider cursor --account <id>")
    })?;
    let provider = app::parse_provider(&provider)?;
    let store = app::open_store()?;
    let readings = history(&store, provider, &account, limit)
        .map_err(|error| CliError::general("history", error.to_string()))?;
    match opts.format {
        OutputFormat::Human => output::print_history(&readings),
        OutputFormat::Json | OutputFormat::Md => {
            output::print_success("history", &readings, opts)?;
        }
    }
    Ok(Code::Success)
}
