//! `InterQuota` command-line client.

mod app;
mod args;
mod cmd;
mod error;
mod exit;
mod logging;
mod output;

use std::process::ExitCode;

use clap::Parser;

use crate::args::Cli;
use crate::output::RenderOpts;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    logging::init(cli.verbose);
    tracing::debug!(
        version = env!("CARGO_PKG_VERSION"),
        format = ?cli.output_format(),
        "starting interquota cli"
    );
    let opts = RenderOpts {
        format: cli.output_format(),
        pretty: cli.pretty,
    };
    match cmd::dispatch(cli).await {
        Ok(code) => {
            tracing::debug!(?code, "command finished");
            code.into()
        }
        Err(error) => {
            tracing::error!(
                error_code = %error.error_code,
                exit = ?error.exit,
                %error,
                "command failed"
            );
            let _ = crate::output::print_error("interquota", &error, opts);
            error.exit.into()
        }
    }
}
