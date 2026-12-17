//! Shell completion generation.

use clap::CommandFactory;
use clap_complete::{Shell, generate};

use crate::args::Cli;
use crate::exit::Code;

/// Writes shell completions to stdout.
#[must_use]
pub fn run(shell: Shell) -> Code {
    let mut command = Cli::command();
    generate(shell, &mut command, "interquota", &mut std::io::stdout());
    Code::Success
}
