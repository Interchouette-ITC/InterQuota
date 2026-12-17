//! Refresh command.

use crate::app::{self, OsContext};
use crate::args::OutputFormat;
use crate::error::CliError;
use crate::exit::Code;
use crate::output::{self, RenderOpts};
use interquota_core::query::list_accounts_for;
use interquota_core::service::UsageService;

/// Refreshes one account or every matching enabled account.
///
/// # Errors
/// Returns an error when refresh or storage fails.
pub async fn run(
    provider: Option<String>,
    account: Option<String>,
    opts: RenderOpts,
) -> Result<Code, CliError> {
    let provider = provider.as_deref().map(app::parse_provider).transpose()?;
    let context = OsContext::new()?;
    let store = app::open_store()?;
    let accounts = list_accounts_for(&store, provider)
        .map_err(|error| CliError::general("refresh", error.to_string()))?;
    let selected: Vec<_> = accounts
        .into_iter()
        .filter(|item| account.as_deref().is_none_or(|id| item.id == id))
        .collect();
    if selected.is_empty() {
        return Err(
            CliError::config("no_accounts", "No matching accounts to refresh")
                .suggest("Run `interquota accounts list` or import a provider first."),
        );
    }
    let mut service = UsageService::new(store);
    let mut refreshed = Vec::new();
    let mut errors = Vec::new();
    for item in selected {
        match service
            .refresh_account(item.provider, &item.id, &app::secrets(), &context.reader())
            .await
        {
            Ok(account) => refreshed.push(serde_json::json!({
                "provider": account.provider.slug(),
                "accountId": account.id,
                "status": account.status,
            })),
            Err(error) => errors.push(serde_json::json!({
                "provider": item.provider.slug(),
                "accountId": item.id,
                "error": error.to_string(),
            })),
        }
    }
    let payload = serde_json::json!({ "refreshed": refreshed, "errors": errors });
    match opts.format {
        OutputFormat::Human => {
            println!("Refreshed {} account(s)", refreshed.len());
            for error in &errors {
                println!("  · {error}");
            }
        }
        OutputFormat::Json | OutputFormat::Md => {
            output::print_success("refresh", payload, opts)?;
        }
    }
    if errors.is_empty() {
        Ok(Code::Success)
    } else {
        Ok(Code::General)
    }
}
