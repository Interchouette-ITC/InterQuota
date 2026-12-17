//! Stderr diagnostics for `--verbose` and `INTERQUOTA_LOG`.
//!
//! Product output (human tables / robot JSON) stays on stdout. Tracing always
//! writes to stderr so `--format json` pipelines stay clean.

use tracing_subscriber::EnvFilter;

const LOG_ENV: &str = "INTERQUOTA_LOG";

/// Installs a stderr tracing subscriber when diagnostics are requested.
///
/// Order of level selection:
/// 1. `INTERQUOTA_LOG` when set (full `EnvFilter` directive)
/// 2. `debug` when `verbose` is true
/// 3. otherwise no subscriber is installed
pub fn init(verbose: bool) {
    let filter = match std::env::var(LOG_ENV) {
        Ok(directives) if !directives.trim().is_empty() => EnvFilter::new(directives),
        _ if verbose => EnvFilter::new("debug"),
        _ => return,
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(true)
        .without_time()
        .try_init();
}
