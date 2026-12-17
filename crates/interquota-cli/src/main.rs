//! `InterQuota` command-line client.

mod app;
mod args;
mod cmd;
mod error;
mod exit;
mod output;

use std::process::ExitCode;

use clap::Parser;

use crate::args::Cli;
use crate::output::RenderOpts;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let opts = RenderOpts {
        format: cli.output_format(),
        pretty: cli.pretty,
        no_color: cli.no_color,
    };
    match cmd::dispatch(cli).await {
        Ok(code) => code.into(),
        Err(error) => {
            let _ = crate::output::print_error("interquota", &error, opts);
            error.exit.into()
        }
    }
}
