//! Provider list, detect, import, connect, and remove commands.

use std::io::{self, Write};
use std::process::Command;

use interquota_core::connection::{ConnectAttempt, ConnectedAccount, START_TIMEOUT};
use interquota_core::query::{detect_local, list_providers};
use interquota_core::service::UsageService;
use tokio::time::timeout;

use crate::app::{self, OsContext};
use crate::args::{OutputFormat, ProviderCommand};
use crate::error::CliError;
use crate::exit::Code;
use crate::output::{self, RenderOpts};

/// Runs a provider subcommand.
///
/// # Errors
/// Returns a CLI error when the operation fails.
pub async fn run(command: ProviderCommand, opts: RenderOpts) -> Result<Code, CliError> {
    match command {
        ProviderCommand::List => list(opts),
        ProviderCommand::Detect => detect(opts),
        ProviderCommand::Import { provider } => import(&provider, opts).await,
        ProviderCommand::Connect { provider } => connect(&provider, opts).await,
        ProviderCommand::Remove { provider, account } => remove(&provider, &account, opts),
    }
}

fn list(opts: RenderOpts) -> Result<Code, CliError> {
    let providers = list_providers();
    match opts.format {
        OutputFormat::Human => output::print_providers(&providers),
        OutputFormat::Json | OutputFormat::Md => {
            output::print_success("providers.list", &providers, opts)?;
        }
    }
    Ok(Code::Success)
}

fn detect(opts: RenderOpts) -> Result<Code, CliError> {
    let context = OsContext::new()?;
    let results = detect_local(&context.reader());
    match opts.format {
        OutputFormat::Human => output::print_detect(&results),
        OutputFormat::Json | OutputFormat::Md => {
            let rows: Vec<_> = results
                .iter()
                .map(|result| {
                    serde_json::json!({
                        "provider": result.provider.slug(),
                        "supported": result.supported,
                        "sessions": result.sessions,
                        "error": result.error,
                    })
                })
                .collect();
            output::print_success("providers.detect", rows, opts)?;
        }
    }
    Ok(Code::Success)
}

async fn import(slug: &str, opts: RenderOpts) -> Result<Code, CliError> {
    let provider = app::parse_provider(slug)?;
    if !provider.can_read_local() {
        return Err(CliError::config(
            "no_local_import",
            format!("{slug} does not support local import"),
        ));
    }
    let context = OsContext::new()?;
    let store = app::open_store()?;
    let mut service = UsageService::new(store);
    let report = service
        .import_local(provider, &context.reader())
        .await
        .map_err(|error| CliError::general("import", error.to_string()))?;
    let payload = serde_json::json!({
        "provider": provider.slug(),
        "imported": report.imported,
        "existing": report.existing,
        "issues": report.issues.iter().map(|issue| issue.message).collect::<Vec<_>>(),
    });
    match opts.format {
        OutputFormat::Human => {
            println!(
                "{}: added {}, already present {}",
                provider.display_name(),
                report.imported,
                report.existing
            );
            for issue in &report.issues {
                println!("  · {}", issue.message);
            }
        }
        OutputFormat::Json | OutputFormat::Md => {
            output::print_success("providers.import", payload, opts)?;
        }
    }
    Ok(Code::Success)
}

async fn connect(slug: &str, opts: RenderOpts) -> Result<Code, CliError> {
    let provider = app::parse_provider(slug)?;
    if !provider.can_connect() {
        return Err(CliError::config(
            "no_connect",
            format!("{slug} does not support Connect"),
        ));
    }
    if provider == interquota_core::Provider::OpencodeGo {
        return connect_opencode_key(opts).await;
    }
    let context = OsContext::new()?;
    let attempt = timeout(
        START_TIMEOUT,
        ConnectAttempt::begin(provider, &context.http),
    )
    .await
    .map_err(|_| CliError::timeout("Timed out starting the connection"))?
    .map_err(|error| CliError::general("connect_start", error.to_string()))?;
    println!("Open this URL to sign in:\n  {}", attempt.url());
    if let Some(code) = attempt.user_code() {
        println!("Device code: {code}");
    }
    let _ = open_browser(attempt.url());
    if attempt.needs_code() {
        eprint!("Paste the authorization code: ");
        let _ = io::stderr().flush();
        let mut code = String::new();
        io::stdin()
            .read_line(&mut code)
            .map_err(|error| CliError::general("stdin", error.to_string()))?;
        let code = code.trim();
        if code.is_empty() {
            return Err(CliError::config(
                "missing_code",
                "No authorization code entered",
            ));
        }
        return finish_connect(attempt, Some(code), opts).await;
    }
    println!("Waiting for browser authorization…");
    finish_connect(attempt, None, opts).await
}

async fn connect_opencode_key(opts: RenderOpts) -> Result<Code, CliError> {
    eprint!("Paste your OpenCode Go API key: ");
    let _ = io::stderr().flush();
    let mut key = String::new();
    io::stdin()
        .read_line(&mut key)
        .map_err(|error| CliError::general("stdin", error.to_string()))?;
    let key = key.trim();
    if key.is_empty() {
        return Err(CliError::config("missing_key", "No API key entered"));
    }
    let context = OsContext::new()?;
    let connected = ConnectedAccount::from_opencode_key(key, &context.reader())
        .await
        .map_err(|error| CliError::general("connect", error.to_string()))?;
    save_connected(connected, opts)
}

async fn finish_connect(
    attempt: ConnectAttempt,
    code: Option<&str>,
    opts: RenderOpts,
) -> Result<Code, CliError> {
    let context = OsContext::new()?;
    let connected =
        attempt
            .complete(&context.reader(), code)
            .await
            .map_err(|error| match error {
                interquota_core::connection::ConnectionError::Expired => {
                    CliError::timeout("The browser sign-in expired")
                }
                other => CliError::general("connect", other.to_string()),
            })?;
    save_connected(connected, opts)
}

fn save_connected(connected: ConnectedAccount, opts: RenderOpts) -> Result<Code, CliError> {
    let store = app::open_store()?;
    let mut service = UsageService::new(store);
    let now = jiff::Timestamp::now().as_second();
    let account = service
        .save_connection(connected, &app::secrets(), now)
        .map_err(|error| CliError::general("save_connection", error.to_string()))?;
    match opts.format {
        OutputFormat::Human => {
            println!(
                "Connected {} ({})",
                interquota_core::display::account_label(&account),
                account.id
            );
        }
        OutputFormat::Json | OutputFormat::Md => {
            output::print_success(
                "providers.connect",
                serde_json::json!({
                    "provider": account.provider.slug(),
                    "accountId": account.id,
                    "label": account.label,
                    "status": account.status,
                }),
                opts,
            )?;
        }
    }
    Ok(Code::Success)
}

fn remove(slug: &str, account_id: &str, opts: RenderOpts) -> Result<Code, CliError> {
    let provider = app::parse_provider(slug)?;
    let store = app::open_store()?;
    let mut service = UsageService::new(store);
    service
        .disconnect(provider, account_id, &app::secrets())
        .map_err(|error| CliError::general("remove", error.to_string()))?;
    match opts.format {
        OutputFormat::Human => println!("Removed {slug} account {account_id}"),
        OutputFormat::Json | OutputFormat::Md => {
            output::print_success(
                "providers.remove",
                serde_json::json!({
                    "provider": slug,
                    "accountId": account_id,
                }),
                opts,
            )?;
        }
    }
    Ok(Code::Success)
}

fn open_browser(url: &str) -> bool {
    let commands = [
        ("xdg-open", vec![url]),
        ("open", vec![url]),
        ("cmd", vec!["/C", "start", url]),
    ];
    for (program, args) in commands {
        if Command::new(program).args(args).spawn().is_ok() {
            return true;
        }
    }
    false
}
