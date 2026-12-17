//! Local diagnostics command.

use crate::app::{self, OsContext};
use crate::args::OutputFormat;
use crate::error::CliError;
use crate::exit::Code;
use crate::output::{self, RenderOpts};
use interquota_core::paths;
use interquota_core::query::{detect_local, list_accounts};

/// Runs local doctor checks.
///
/// # Errors
/// Returns an error when rendering fails.
pub fn run(opts: RenderOpts) -> Result<Code, CliError> {
    let mut lines = Vec::new();
    let mut attention = false;

    match paths::database_path() {
        Ok(path) => {
            let exists = paths::path_exists(&path);
            lines.push(format!(
                "database: {} ({})",
                path.display(),
                if exists { "present" } else { "missing" }
            ));
            if exists {
                match app::open_store() {
                    Ok(store) => match list_accounts(&store) {
                        Ok(accounts) => lines.push(format!("accounts: {}", accounts.len())),
                        Err(error) => {
                            attention = true;
                            lines.push(format!("accounts: error · {error}"));
                        }
                    },
                    Err(error) => {
                        attention = true;
                        lines.push(format!("database: open failed · {error}"));
                    }
                }
            }
        }
        Err(error) => {
            attention = true;
            lines.push(format!("database: {error}"));
        }
    }

    match OsContext::new() {
        Ok(context) => {
            let results = detect_local(&context.reader());
            let supported = results.iter().filter(|result| result.supported).count();
            let with_sessions = results
                .iter()
                .filter(|result| result.sessions.is_some_and(|count| count > 0))
                .count();
            lines.push(format!(
                "local detect: {supported} supported readers, {with_sessions} with sessions"
            ));
            for result in results.iter().filter(|result| result.error.is_some()) {
                attention = true;
                lines.push(format!(
                    "detect {}: {}",
                    result.provider.slug(),
                    result.error.as_deref().unwrap_or("error")
                ));
            }
        }
        Err(error) => {
            attention = true;
            lines.push(format!("local context: {error}"));
        }
    }

    match opts.format {
        OutputFormat::Human => output::print_doctor(&lines, attention),
        OutputFormat::Json | OutputFormat::Md => {
            output::print_success(
                "doctor",
                serde_json::json!({
                    "lines": lines,
                    "needsAttention": attention,
                }),
                opts,
            )?;
        }
    }
    if attention {
        Ok(Code::General)
    } else {
        Ok(Code::Success)
    }
}
