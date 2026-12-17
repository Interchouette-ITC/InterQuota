//! Command implementations.

mod accounts;
mod completions;
mod doctor;
mod history;
mod mcp;
mod providers;
mod refresh;
mod usage;

use crate::args::{Cli, Commands};
use crate::error::CliError;
use crate::exit::Code;
use crate::output::RenderOpts;

pub use accounts::run as accounts;
pub use completions::run as completions;
pub use doctor::run as doctor;
pub use history::run as history;
pub use mcp::run as mcp;
pub use providers::run as providers;
pub use refresh::run as refresh;
pub use usage::run as usage;

/// Dispatches the selected command.
///
/// # Errors
/// Returns a [`CliError`] when the command fails.
pub async fn dispatch(cli: Cli) -> Result<Code, CliError> {
    let opts = RenderOpts {
        format: cli.output_format(),
        pretty: cli.pretty,
        no_color: cli.no_color,
    };
    match cli.command.unwrap_or(Commands::Usage {
        provider: None,
        account: None,
    }) {
        Commands::Providers { command } => providers(command, opts).await,
        Commands::Accounts { provider } => accounts(provider, opts),
        Commands::Usage { provider, account } => usage(provider, account, opts),
        Commands::Status => usage(None, None, opts),
        Commands::Refresh { provider, account } => refresh(provider, account, opts).await,
        Commands::History {
            provider,
            account,
            limit,
        } => history(provider, account, limit, opts),
        Commands::Doctor => doctor(opts),
        Commands::Completions { shell } => Ok(completions(shell)),
        Commands::Mcp { transport } => mcp(transport).await,
    }
}
