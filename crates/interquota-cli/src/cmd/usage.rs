//! Usage and status commands.

use crate::app;
use crate::args::OutputFormat;
use crate::error::CliError;
use crate::exit::Code;
use crate::output::{self, RenderOpts};
use interquota_core::query::account_usage;

/// Shows usage for saved accounts.
///
/// # Errors
/// Returns an error when the provider slug is unknown or storage fails.
pub fn run(
    provider: Option<String>,
    account: Option<String>,
    opts: RenderOpts,
) -> Result<Code, CliError> {
    let provider = match provider {
        Some(slug) => Some(app::parse_provider(&slug)?),
        None => None,
    };
    let store = app::open_store()?;
    let now = jiff::Timestamp::now().as_second();
    let rows = account
        .map_or_else(
            || account_usage(&store, provider, None, now),
            |id| account_usage(&store, provider, Some(id.as_str()), now),
        )
        .map_err(|error| CliError::general("usage", error.to_string()))?;
    match opts.format {
        OutputFormat::Human => output::print_usage(&rows),
        OutputFormat::Json | OutputFormat::Md => output::print_success("usage", &rows, opts)?,
    }
    Ok(Code::Success)
}
