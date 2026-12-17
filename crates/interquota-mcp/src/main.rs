//! `InterQuota` MCP binary.

use clap::{Parser, ValueEnum};

#[derive(Parser, Debug)]
#[command(name = "interquota-mcp")]
#[command(version, about = "InterQuota MCP server")]
struct Args {
    /// Transport to serve.
    #[arg(long, value_enum, default_value_t = Transport::Stdio)]
    transport: Transport,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
enum Transport {
    /// Standard input/output.
    #[default]
    Stdio,
    /// Authenticated loopback Streamable HTTP.
    Http,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    match args.transport {
        Transport::Stdio => interquota_mcp::run_stdio().await,
        Transport::Http => interquota_mcp::run_http_from_env().await,
    }
}
