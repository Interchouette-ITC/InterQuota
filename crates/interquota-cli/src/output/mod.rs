//! Human, JSON, and Markdown renderers for CLI results.

mod human;
mod robot;

use serde::Serialize;
use serde_json::Value;

use crate::args::OutputFormat;
use crate::error::CliError;
use interquota_core::robot::{RobotEnvelope, RobotError, Runtime};

pub use human::{
    print_accounts, print_detect, print_doctor, print_history, print_providers, print_usage,
};

/// Shared rendering options.
#[derive(Clone, Copy, Debug)]
pub struct RenderOpts {
    /// Selected output format.
    pub format: OutputFormat,
    /// Pretty-print JSON when format is JSON.
    pub pretty: bool,
    /// Disable ANSI color in human mode.
    #[allow(dead_code)]
    pub no_color: bool,
}

/// Prints a successful payload using the selected format.
///
/// # Errors
/// Returns an error when serialization fails.
pub fn print_success(
    command: &str,
    data: impl Serialize,
    opts: RenderOpts,
) -> Result<(), CliError> {
    match opts.format {
        OutputFormat::Human => Ok(()),
        OutputFormat::Json | OutputFormat::Md => {
            let value = serde_json::to_value(data).map_err(|error| {
                CliError::general("serialize", format!("Could not serialize output: {error}"))
            })?;
            print_envelope(command, value, Vec::new(), opts)
        }
    }
}

/// Prints a robot envelope to stdout.
///
/// # Errors
/// Returns an error when serialization fails.
pub fn print_envelope(
    command: &str,
    data: Value,
    errors: Vec<RobotError>,
    opts: RenderOpts,
) -> Result<(), CliError> {
    let envelope = RobotEnvelope::new(
        command,
        data,
        errors,
        Runtime::Cli,
        match opts.format {
            OutputFormat::Human => "human",
            OutputFormat::Json => "json",
            OutputFormat::Md => "md",
        },
        jiff::Timestamp::now().to_string(),
    );
    match opts.format {
        OutputFormat::Human => Ok(()),
        OutputFormat::Json => {
            let text = if opts.pretty {
                serde_json::to_string_pretty(&envelope)
            } else {
                serde_json::to_string(&envelope)
            }
            .map_err(|error| {
                CliError::general("serialize", format!("Could not serialize JSON: {error}"))
            })?;
            println!("{text}");
            Ok(())
        }
        OutputFormat::Md => {
            println!("```json");
            println!(
                "{}",
                serde_json::to_string_pretty(&envelope).map_err(|error| {
                    CliError::general(
                        "serialize",
                        format!("Could not serialize Markdown: {error}"),
                    )
                })?
            );
            println!("```");
            Ok(())
        }
    }
}

/// Prints a CLI error for the selected format.
///
/// # Errors
/// Returns an error when serialization fails.
pub fn print_error(command: &str, error: &CliError, opts: RenderOpts) -> Result<(), CliError> {
    match opts.format {
        OutputFormat::Human => {
            eprintln!("{error}");
            for suggestion in &error.suggestions {
                eprintln!("  · {suggestion}");
            }
            Ok(())
        }
        OutputFormat::Json | OutputFormat::Md => print_envelope(
            command,
            Value::Null,
            vec![RobotError {
                error_code: error.error_code.clone(),
                message: error.message.clone(),
                suggestions: error.suggestions.clone(),
            }],
            opts,
        ),
    }
}
