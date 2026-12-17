//! Clap argument definitions for the `InterQuota` CLI.

use clap::{Parser, Subcommand, ValueEnum};
use clap_complete::Shell;

/// `InterQuota` - read coding-agent quotas from the command line.
#[derive(Parser, Debug)]
#[command(name = "interquota")]
#[command(version, about, long_about = None)]
#[command(propagate_version = true)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Output format (defaults to human).
    #[arg(long, value_enum, global = true)]
    pub format: Option<OutputFormat>,

    /// Shorthand for `--format json`.
    #[arg(long, global = true)]
    pub json: bool,

    /// Pretty-print JSON output.
    #[arg(long, global = true)]
    pub pretty: bool,

    /// Print tracing diagnostics on stderr (`debug`, or `INTERQUOTA_LOG`).
    #[arg(short, long, global = true)]
    pub verbose: bool,
}

impl Cli {
    /// Resolves the effective output format from flags.
    ///
    /// `--json` wins over `--format`. When neither is set, returns
    /// [`OutputFormat::Human`].
    #[must_use]
    pub const fn output_format(&self) -> OutputFormat {
        if self.json {
            return OutputFormat::Json;
        }
        match self.format {
            Some(format) => format,
            None => OutputFormat::Human,
        }
    }
}

/// Available top-level commands.
#[derive(Subcommand, Debug)]
pub enum Commands {
    /// List provider capabilities and run import, connect, or remove.
    Providers {
        #[command(subcommand)]
        command: ProviderCommand,
    },
    /// List saved accounts.
    Accounts {
        /// Limit to one provider slug.
        #[arg(long)]
        provider: Option<String>,
    },
    /// Show usage windows for saved accounts (default command).
    Usage {
        /// Limit to one provider slug.
        #[arg(long)]
        provider: Option<String>,
        /// Limit to one account id.
        #[arg(long)]
        account: Option<String>,
    },
    /// Alias for `usage` without filters.
    Status,
    /// Refresh usage for one account or every enabled account.
    Refresh {
        /// Limit to one provider slug.
        #[arg(long)]
        provider: Option<String>,
        /// Limit to one account id.
        #[arg(long)]
        account: Option<String>,
    },
    /// Show bounded usage history.
    History {
        /// Provider slug (required with `--account`).
        #[arg(long)]
        provider: Option<String>,
        /// Account id.
        #[arg(long)]
        account: Option<String>,
        /// Maximum readings to return.
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Check local database and provider detection.
    Doctor,
    /// Generate shell completions.
    Completions {
        /// Shell to generate completions for.
        shell: Shell,
    },
    /// Run the MCP server (stdio or HTTP).
    Mcp {
        /// Transport to serve.
        #[arg(long, value_enum, default_value_t = McpTransport::Stdio)]
        transport: McpTransport,
    },
}

/// Provider subcommands.
#[derive(Subcommand, Debug)]
pub enum ProviderCommand {
    /// List providers and their capabilities.
    List,
    /// Detect local sign-ins.
    Detect,
    /// Import local accounts for a provider.
    Import {
        /// Provider slug.
        provider: String,
    },
    /// Start an interactive connection flow.
    Connect {
        /// Provider slug.
        provider: String,
    },
    /// Disconnect or remove one account.
    Remove {
        /// Provider slug.
        provider: String,
        /// Account id.
        account: String,
    },
}

/// Output format for CLI rendering.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum OutputFormat {
    /// Human-readable tables and prose.
    #[default]
    Human,
    /// Versioned JSON envelope.
    Json,
    /// Compact Markdown suitable for agents.
    Md,
}

/// MCP transport selected from the CLI.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum McpTransport {
    /// Standard input/output.
    #[default]
    Stdio,
    /// Authenticated loopback Streamable HTTP.
    Http,
}
