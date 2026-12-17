//! Account list command.

use crate::app;
use crate::args::OutputFormat;
use crate::error::CliError;
use crate::exit::Code;
use crate::output::{self, RenderOpts};
use interquota_core::query::list_accounts_for;

/// Lists saved accounts.
///
/// # Errors
/// Returns an error when the provider slug is unknown or storage fails.
pub fn run(provider: Option<String>, opts: RenderOpts) -> Result<Code, CliError> {
    let provider = match provider {
        Some(slug) => Some(app::parse_provider(&slug)?),
        None => None,
    };
    let store = app::open_store()?;
    let accounts = list_accounts_for(&store, provider)
        .map_err(|error| CliError::general("accounts", error.to_string()))?;
    match opts.format {
        OutputFormat::Human => output::print_accounts(&accounts),
        OutputFormat::Json | OutputFormat::Md => {
            output::print_success("accounts.list", &accounts, opts)?;
        }
    }
    Ok(Code::Success)
}
