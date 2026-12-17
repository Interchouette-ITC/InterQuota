use base64::Engine;
use serde_json::{Value, json};

use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, first_text, jwt_claims,
    number, text, time_at,
};
use crate::model::{AccountStatus, Provider, UsageWindow, bounded_percent};
use crate::ports::{HttpRequest, Method, ReadError, ReaderContext, request_json, token};

/// Google OAuth client id for the public Antigravity installed application.
pub const CLIENT_ID: &str =
    "1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com";
/// Google OAuth client secret for the public Antigravity installed application.
pub const CLIENT_SECRET: &str = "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";
const SERVICE: &str = "https://daily-cloudcode-pa.googleapis.com";

/// Local Antigravity / Gemini OAuth credential reader.
pub struct Reader;

struct Login {
    access: String,
    refresh: Option<String>,
    expires: Option<i64>,
    email: Option<String>,
    client: Option<String>,
    owned: bool,
}

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Antigravity
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let home = context.locations.home.join(".gemini");
        let cli = load_login(
            context
                .files
                .read(&home.join("antigravity-cli/antigravity-oauth-token")),
            true,
        );
        let keyring = load_login(context.external.lookup("gemini", "antigravity"), true);
        let shared = load_login(context.files.read(&home.join("oauth_creds.json")), false);
        let cli_active = cli.as_ref().is_ok_and(|login| {
            login.as_ref().is_some_and(|login| {
                login
                    .expires
                    .is_none_or(|expiry| expiry > context.clock.unix_seconds() + 60)
            })
        });
        let any_login = [&cli, &keyring, &shared]
            .into_iter()
            .any(|source| matches!(source, Ok(Some(_))));
        let logins = if !any_login {
            [shared, cli, keyring]
        } else if cli_active {
            [cli, keyring, shared]
        } else {
            [keyring, cli, shared]
        };
        let mut sessions: LocalSessions<'a> = logins
            .into_iter()
            .filter_map(Result::transpose)
            .map(|result| {
                let login = result?;
                let email = login.email.as_deref().map(str::to_ascii_lowercase);
                let scope = email
                    .as_deref()
                    .or(login.refresh.as_deref())
                    .unwrap_or(&login.access);
                let id = super::account_id(&[scope]);
                let label = login.email.clone().unwrap_or_else(|| {
                    format!("Local Antigravity sign-in · {}", super::short_scope(&id))
                });
                Ok(LocalSession::new(id, label, fetch_usage(context, login)))
            })
            .collect();
        sessions.sort_by_key(Result::is_err);
        Ok(sessions)
    }
}

async fn fetch_usage(
    context: &ReaderContext<'_>,
    login: Login,
) -> Result<ProviderUsage, ReadError> {
    if login.client.as_deref().is_some_and(|id| id != CLIENT_ID)
        || (login.client.is_none() && !login.owned)
    {
        return Err(ReadError::new(
            AccountStatus::InvalidData,
            "Google login belongs to another OAuth client",
        ));
    }
    let access = if login
        .expires
        .is_some_and(|expiry| expiry <= context.clock.unix_seconds() + 60)
    {
        let refresh = login.refresh.as_deref().ok_or(ReadError::new(
            AccountStatus::Expired,
            "Antigravity login has expired",
        ))?;
        let request = HttpRequest {
            method: Method::Post,
            url: "https://oauth2.googleapis.com/token".to_owned(),
            headers: Vec::new(),
            json: None,
            form: Some(vec![
                ("client_id", CLIENT_ID.to_owned()),
                ("client_secret", CLIENT_SECRET.to_owned()),
                ("refresh_token", refresh.to_owned()),
                ("grant_type", "refresh_token".to_owned()),
            ]),
        };
        let result = request_json(context.http, request).await?;
        token(result.get("access_token"))?
    } else {
        login.access
    };
    let metadata = json!({
        "mode": "FULL_ELIGIBILITY_CHECK",
        "metadata": {
            "ideName": "antigravity", "ideType": "ANTIGRAVITY", "ideVersion": "1.20.5",
            "pluginVersion": env!("CARGO_PKG_VERSION"), "platform": platform(),
            "updateChannel": "stable", "pluginType": "GEMINI"
        }
    });
    let load = call(context, &access, "v1internal:loadCodeAssist", metadata).await?;
    let project = text(&load, &["cloudaicompanionProject"])
        .or_else(|| {
            load.get("cloudaicompanionProject")
                .and_then(|value| first_text(value, &[&["id"], &["projectId"]]))
        })
        .ok_or(ReadError::new(
            AccountStatus::InvalidData,
            "Antigravity project is absent",
        ))?;
    let project = json!({ "project": project });
    call(
        context,
        &access,
        "v1internal:fetchAvailableModels",
        project.clone(),
    )
    .await?;
    let quota = call(
        context,
        &access,
        "v1internal:retrieveUserQuotaSummary",
        project,
    )
    .await?;
    let plan = first_text(&load, &[&["paidTier", "name"], &["currentTier", "name"]]);
    Ok(usage(&quota, login.email).with_plan(plan))
}

fn load_login(
    raw: Result<Option<Vec<u8>>, ReadError>,
    owned: bool,
) -> Result<Option<Login>, ReadError> {
    raw?.map(|bytes| parse_login(&bytes, owned)).transpose()
}

fn parse_login(bytes: &[u8], owned: bool) -> Result<Login, ReadError> {
    let decoded;
    let input = if let Some(encoded) = bytes.strip_prefix(b"go-keyring-base64:") {
        decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded.trim_ascii())
            .map_err(|_| {
                ReadError::new(
                    AccountStatus::InvalidData,
                    "Antigravity login has invalid encoding",
                )
            })?;
        decoded.as_slice()
    } else {
        bytes
    };
    let raw = serde_json::from_slice::<Value>(input).map_err(|_| {
        ReadError::new(
            AccountStatus::InvalidData,
            "Antigravity login has invalid JSON",
        )
    })?;
    decode(&raw, owned).ok_or(ReadError::new(
        AccountStatus::InvalidData,
        "Antigravity login has no access token",
    ))
}

fn decode(raw: &Value, owned: bool) -> Option<Login> {
    let fields = raw.get("token").unwrap_or(raw);
    let access = token(fields.get("access_token")).ok()?;
    let identity = text(raw, &["id_token"]).and_then(|jwt| jwt_claims(&jwt));
    Some(Login {
        access,
        refresh: text(fields, &["refresh_token"]),
        expires: time_at(fields, &["expiry"]).or_else(|| time_at(fields, &["expiry_date"])),
        email: text(raw, &["id_token_email"]).or_else(|| {
            identity
                .as_ref()
                .and_then(|claims| text(claims, &["email"]))
        }),
        client: identity.as_ref().and_then(|claims| text(claims, &["aud"])),
        owned,
    })
}

async fn call(
    context: &ReaderContext<'_>,
    access: &str,
    endpoint: &str,
    payload: Value,
) -> Result<Value, ReadError> {
    let agent = match endpoint {
        "v1internal:retrieveUserQuotaSummary" => {
            format!("antigravity/cli/1.4.10 {}/{}", os(), arch())
        }
        "v1internal:loadCodeAssist" => format!(
            "antigravity/1.20.5 {}/{} google-api-nodejs-client/10.3.0",
            os(),
            arch()
        ),
        _ => format!("antigravity/1.20.5 {}/{}", os(), arch()),
    };
    request_json(
        context.http,
        HttpRequest {
            method: Method::Post,
            url: format!("{SERVICE}/{endpoint}"),
            headers: vec![
                bearer(access),
                ("x-goog-api-client", "gl-node/22.21.1".to_owned()),
                ("user-agent", agent),
            ],
            json: Some(payload),
            form: None,
        },
    )
    .await
}

fn usage(raw: &Value, label: Option<String>) -> ProviderUsage {
    let mut groups = Vec::new();
    if let Some(items) = at(raw, &["groups"]).and_then(Value::as_array) {
        for group in items {
            let group_name = text(group, &["displayName"])
                .unwrap_or_default()
                .to_ascii_lowercase();
            if let Some(buckets) = group.get("buckets").and_then(Value::as_array) {
                for bucket in buckets {
                    let id = text(bucket, &["bucketId"])
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let pool = if group_name.contains("argon") {
                        "Argon"
                    } else if group_name.contains("claude") || group_name.contains("gpt") {
                        "Claude/GPT"
                    } else if group_name.contains("gemini") {
                        "Gemini"
                    } else if id.contains("argon") {
                        "Argon"
                    } else if id.starts_with("gemini") {
                        "Gemini"
                    } else if ["3p", "claude", "gpt"]
                        .iter()
                        .any(|prefix| id.starts_with(prefix))
                    {
                        "Claude/GPT"
                    } else {
                        continue;
                    };
                    let window = text(bucket, &["window"])
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let period = if window == "weekly" || id.ends_with("weekly") {
                        "Wk"
                    } else if window == "5h" || id.ends_with("5h") {
                        "5h"
                    } else {
                        continue;
                    };
                    groups.push((pool, period, bucket));
                }
            }
        }
    }
    let mut windows = Vec::new();
    for pool in ["Gemini", "Claude/GPT", "Argon"] {
        for period in ["5h", "Wk"] {
            let bucket = groups
                .iter()
                .find(|(name, size, _)| *name == pool && *size == period)
                .map(|(_, _, item)| *item);
            if pool == "Argon" && bucket.is_none() {
                continue;
            }
            let remaining = bucket.and_then(|item| {
                if item.get("disabled").and_then(Value::as_bool) == Some(true) {
                    Some(0)
                } else {
                    number(item, &["remainingFraction"])
                        .and_then(|ratio| bounded_percent(ratio * 100.0))
                }
            });
            let label = if pool == "Gemini" {
                period.to_owned()
            } else {
                format!("{pool} {period}")
            };
            windows.push(UsageWindow::new(
                label,
                remaining,
                bucket
                    .and_then(|item| time_at(item, &["resetTime"]))
                    .filter(|reset| *reset > 0),
            ));
        }
    }
    ProviderUsage::new(label, windows)
}

fn os() -> &'static str {
    normalize_os(std::env::consts::OS)
}
fn normalize_os(os: &str) -> &'static str {
    match os {
        "macos" => "darwin",
        "windows" => "windows",
        _ => "linux",
    }
}
fn arch() -> &'static str {
    normalize_arch(std::env::consts::ARCH)
}
fn normalize_arch(arch: &str) -> &'static str {
    if arch == "aarch64" { "arm64" } else { "amd64" }
}
fn platform() -> &'static str {
    platform_for(os(), arch())
}
fn platform_for(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("darwin", "arm64") => "DARWIN_ARM64",
        ("darwin", _) => "DARWIN_AMD64",
        ("windows", _) => "WINDOWS_AMD64",
        ("linux", "arm64") => "LINUX_ARM64",
        _ => "LINUX_AMD64",
    }
}

#[cfg(test)]
#[path = "../../tests/support/antigravity.rs"]
mod tests;

/// Queries the connected Antigravity account with an application-owned token.
pub async fn fetch_connected_usage(
    context: &ReaderContext<'_>,
    access: String,
) -> Result<ProviderUsage, ReadError> {
    fetch_usage(
        context,
        Login {
            access,
            refresh: None,
            expires: None,
            email: None,
            client: None,
            owned: true,
        },
    )
    .await
}
