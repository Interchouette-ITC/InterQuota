use super::{
    LocalProvider, LocalSession, LocalSessions, ProviderUsage, at, bearer, get_request, number,
    text, timestamp,
};
use crate::model::{AccountStatus, Provider, UsageWindow, remaining_from_used};
use crate::ports::{ReadError, ReaderContext, request_json};
use num_traits::ToPrimitive;
use serde_json::Value;

const OIDC_KEYRING_SERVICES: &[&str] = &["ai.mistral.vibe.oidc", "ai.mistral.vibe", "vibe"];
const API_KEY_KEYRING_SERVICES: &[&str] = &["ai.mistral.vibe", "vibe"];
const OIDC_ENTRY: &str = "cli-oidc:v1:tokens";
const API_KEY_ENTRY: &str = "MISTRAL_API_KEY";
const DEFAULT_API_BASE: &str = "https://api.mistral.ai";
const DESKTOP_APP: &str = "le-chat-desktop";

/// Local Vibe CLI / Desktop credential reader.
pub struct Reader;

impl LocalProvider for Reader {
    fn provider(&self) -> Provider {
        Provider::Mistral
    }

    fn scan<'a>(&self, context: &'a ReaderContext<'a>) -> Result<LocalSessions<'a>, ReadError> {
        let cli = cli_session(context);
        let desktop = desktop::session(context);
        match (cli, desktop) {
            (Err(error), None) => Err(error),
            // Prefer a usable Desktop session over a CLI discovery error so refresh
            // and import can still fetch usage, while keeping the CLI diagnostic.
            (Err(error), Some(Ok(desktop))) => Ok(vec![Ok(desktop), Err(error)]),
            (Err(error), Some(Err(desktop_error))) => Ok(vec![Err(error), Err(desktop_error)]),
            (Ok(cli), desktop) => Ok(std::iter::once(Ok(cli)).chain(desktop).collect()),
        }
    }
}

fn cli_session<'a>(context: &'a ReaderContext<'a>) -> Result<LocalSession<'a>, ReadError> {
    match oidc_cli_session(context) {
        Ok(Some(session)) => Ok(session),
        Ok(None) => api_key_session(context),
        Err(error)
            if matches!(
                error.status,
                AccountStatus::Expired | AccountStatus::Unauthorized | AccountStatus::Unavailable
            ) =>
        {
            match api_key_session(context) {
                Ok(session) => Ok(session),
                Err(api_error) if api_error.status == AccountStatus::Missing => Err(error),
                Err(api_error) => Err(api_error),
            }
        }
        Err(error) => Err(error),
    }
}

fn oidc_cli_session<'a>(
    context: &'a ReaderContext<'a>,
) -> Result<Option<LocalSession<'a>>, ReadError> {
    let Some(raw) = read_oidc_bundle(context)? else {
        return Ok(None);
    };
    let tokens = parse_oidc_tokens(&raw)?;
    if token_expired(tokens.expires_at, context) {
        return Err(ReadError::new(
            AccountStatus::Expired,
            "Vibe login has expired",
        ));
    }
    Ok(Some(session_from_oidc(context, tokens, "Vibe CLI")?))
}

fn read_oidc_bundle(context: &ReaderContext<'_>) -> Result<Option<Vec<u8>>, ReadError> {
    let mut unavailable = None;
    for service in OIDC_KEYRING_SERVICES {
        match context.external.lookup(service, OIDC_ENTRY) {
            Ok(Some(bytes)) => return Ok(Some(bytes)),
            Ok(None) => {}
            Err(error) if error.status == AccountStatus::Unavailable => {
                unavailable.get_or_insert(error);
            }
            Err(error) => return Err(error),
        }
    }
    let path = context.locations.vibe.join("oidc_tokens.json");
    if let Some(bytes) = context.files.read(&path)? {
        let store: Value = serde_json::from_slice(&bytes).map_err(|_| {
            ReadError::new(
                AccountStatus::InvalidData,
                "Vibe OIDC token store is invalid JSON",
            )
        })?;
        let entry = store
            .get("entries")
            .and_then(|entries| entries.get(OIDC_ENTRY))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if let Some(value) = entry {
            return Ok(Some(value.as_bytes().to_vec()));
        }
    }
    if let Some(error) = unavailable {
        return Err(error);
    }
    Ok(None)
}

fn api_key_session<'a>(context: &'a ReaderContext<'a>) -> Result<LocalSession<'a>, ReadError> {
    let key = read_api_key(context)?.ok_or(ReadError::new(
        AccountStatus::Missing,
        "Vibe login is absent",
    ))?;
    // API keys carry no tenant proof; do not bind account identity to whoami cache.
    let api_base = DEFAULT_API_BASE.to_owned();
    let id = account_id_for(None, None, Some(key.as_str()));
    let label = format!("Vibe CLI · {}", super::short_scope(&id));
    let auth = Auth::ApiKey { key };
    Ok(LocalSession::new(id, label, async move {
        fetch_usage(context, &auth, &api_base, None).await
    }))
}

fn read_api_key(context: &ReaderContext<'_>) -> Result<Option<String>, ReadError> {
    if let Some(bytes) = context.files.read(&context.locations.vibe.join(".env"))?
        && let Some(key) = env_value(&bytes, API_KEY_ENTRY)
    {
        return Ok(Some(key));
    }
    let mut unavailable = None;
    for service in API_KEY_KEYRING_SERVICES {
        match context.external.lookup(service, API_KEY_ENTRY) {
            Ok(Some(bytes)) => {
                let key = String::from_utf8(bytes)
                    .map_err(|_| {
                        ReadError::new(
                            AccountStatus::InvalidData,
                            "Vibe API key is not valid UTF-8",
                        )
                    })?
                    .trim()
                    .to_owned();
                if !key.is_empty() {
                    return Ok(Some(key));
                }
            }
            Ok(None) => {}
            Err(error) if error.status == AccountStatus::Unavailable => {
                unavailable.get_or_insert(error);
            }
            Err(error) => return Err(error),
        }
    }
    if let Some(error) = unavailable {
        return Err(error);
    }
    Ok(None)
}

fn env_value(bytes: &[u8], name: &str) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=')?;
        if key.trim() != name {
            continue;
        }
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        if !value.is_empty() {
            return Some(value.to_owned());
        }
    }
    None
}

struct OidcTokens {
    id_token: String,
    expires_at: Option<i64>,
    organization_id: Option<String>,
    workspace_id: Option<String>,
    subject: Option<String>,
}

fn parse_oidc_tokens(bytes: &[u8]) -> Result<OidcTokens, ReadError> {
    let root: Value = serde_json::from_slice(bytes).map_err(|_| {
        ReadError::new(
            AccountStatus::InvalidData,
            "Vibe OIDC credentials are invalid JSON",
        )
    })?;
    // CLI stores snake_case at the root; Desktop v2 nests camelCase under `tokens`.
    let tokens = at(&root, &["tokens"]).unwrap_or(&root);
    let id_token = text(tokens, &["id_token"])
        .or_else(|| text(tokens, &["idToken"]))
        .ok_or(ReadError::new(
            AccountStatus::InvalidData,
            "Vibe OIDC credentials have no ID token",
        ))?;
    let tenant = at(tokens, &["tenant"]).or_else(|| at(&root, &["tenant"]));
    let organization_id = tenant
        .and_then(|tenant| {
            text(tenant, &["organization_id"]).or_else(|| text(tenant, &["organizationId"]))
        })
        .or_else(|| text(tokens, &["organization_id"]))
        .or_else(|| text(tokens, &["organizationId"]))
        .or_else(|| text(&root, &["organization_id"]));
    let workspace_id = tenant
        .and_then(|tenant| {
            text(tenant, &["workspace_id"]).or_else(|| text(tenant, &["workspaceId"]))
        })
        .or_else(|| text(tokens, &["workspace_id"]))
        .or_else(|| text(tokens, &["workspaceId"]))
        .or_else(|| text(&root, &["workspace_id"]));
    let subject = text(tokens, &["subject"])
        .or_else(|| text(tokens, &["sub"]))
        .or_else(|| text(&root, &["subject"]))
        .or_else(|| text(&root, &["sub"]));
    let expires_at = number(tokens, &["id_token_expires_at"])
        .or_else(|| number(tokens, &["idTokenExpiresAt"]))
        .or_else(|| number(tokens, &["expires_at"]))
        .or_else(|| number(tokens, &["expiresAt"]))
        .filter(|value| value.is_finite() && *value > 0.0)
        .and_then(|value| {
            // Desktop may store millisecond epochs.
            let seconds = if value > 10_000_000_000.0 {
                value / 1000.0
            } else {
                value
            };
            seconds.to_i64()
        });
    Ok(OidcTokens {
        id_token,
        expires_at,
        organization_id,
        workspace_id,
        subject,
    })
}

fn session_from_oidc<'a>(
    context: &'a ReaderContext<'a>,
    tokens: OidcTokens,
    source: &'static str,
) -> Result<LocalSession<'a>, ReadError> {
    if token_expired(tokens.expires_at, context) {
        return Err(ReadError::new(
            AccountStatus::Expired,
            "Vibe login has expired",
        ));
    }
    let whoami = matching_whoami(
        context,
        tokens.organization_id.as_deref(),
        tokens.workspace_id.as_deref(),
    );
    let organization = tokens.organization_id.clone();
    let workspace = tokens.workspace_id.clone().or_else(|| {
        whoami
            .as_ref()
            .and_then(|payload| text(payload, &["workspace_id"]))
    });
    let organization_name = whoami
        .as_ref()
        .and_then(|payload| text(payload, &["organization_name"]));
    let api_base = api_base_from(whoami.as_ref());
    let identity = organization
        .as_deref()
        .or(tokens.subject.as_deref())
        .unwrap_or(&tokens.id_token);
    let id = account_id_for(Some(identity), workspace.as_deref(), None);
    let label = organization_name.map_or_else(
        || format!("{source} · {}", super::short_scope(&id)),
        |name| format!("{source} · {name}"),
    );
    let plan = whoami
        .as_ref()
        .and_then(|payload| text(payload, &["plan_name"]))
        .and_then(|name| plan_title(&name));
    let auth = Auth::Oidc {
        id_token: tokens.id_token,
        organization_id: organization,
        workspace_id: workspace,
        expires_at: tokens.expires_at,
    };
    Ok(LocalSession::new(id, label, async move {
        fetch_usage(context, &auth, &api_base, plan).await
    }))
}

fn token_expired(expires_at: Option<i64>, context: &ReaderContext<'_>) -> bool {
    expires_at.is_some_and(|expiry| expiry <= context.clock.unix_seconds())
}

/// Returns whoami cache metadata only when it matches the credential tenant.
fn matching_whoami(
    context: &ReaderContext<'_>,
    organization: Option<&str>,
    workspace: Option<&str>,
) -> Option<Value> {
    let organization = organization.filter(|value| !value.is_empty())?;
    let bytes = context
        .files
        .read(&context.locations.vibe.join("whoami_cache.json"))
        .ok()
        .flatten()?;
    let root: Value = serde_json::from_slice(&bytes).ok()?;
    let object = root.as_object()?;
    object.values().find_map(|entry| {
        let payload = entry
            .get("payload")
            .cloned()
            .filter(Value::is_object)
            .or_else(|| entry.as_object().map(|_| entry.clone()))?;
        let cached_org = text(&payload, &["organization_id"])?;
        if cached_org != organization {
            return None;
        }
        if let Some(wanted) = workspace.filter(|value| !value.is_empty()) {
            let cached_workspace = text(&payload, &["workspace_id"])?;
            if cached_workspace != wanted {
                return None;
            }
        }
        Some(payload)
    })
}

fn api_base_from(whoami: Option<&Value>) -> String {
    whoami
        .and_then(|payload| text(payload, &["api_base"]))
        .and_then(|base| approved_api_base(&base))
        .unwrap_or_else(|| DEFAULT_API_BASE.to_owned())
}

/// Accepts only known Mistral billing origins from local cache metadata.
fn approved_api_base(candidate: &str) -> Option<String> {
    let rest = candidate.trim().strip_prefix("https://")?;
    if rest.contains('@') {
        return None;
    }
    let host = rest
        .split(['/', '?', '#'])
        .next()?
        .trim()
        .to_ascii_lowercase();
    match host.as_str() {
        "api.mistral.ai" | "api.eu.mistral.ai" => Some(format!("https://{host}")),
        _ => None,
    }
}

fn account_id_for(
    organization: Option<&str>,
    workspace: Option<&str>,
    fallback: Option<&str>,
) -> String {
    if let Some(organization) = organization.filter(|value| !value.is_empty()) {
        return super::account_id(&[organization, workspace.unwrap_or_default()]);
    }
    super::account_id(&[fallback.unwrap_or_default()])
}

enum Auth {
    Oidc {
        id_token: String,
        organization_id: Option<String>,
        workspace_id: Option<String>,
        expires_at: Option<i64>,
    },
    ApiKey {
        key: String,
    },
}

/// Reads Mistral subscription and monthly budget windows for a credential.
async fn fetch_usage(
    context: &ReaderContext<'_>,
    auth: &Auth,
    api_base: &str,
    cached_plan: Option<String>,
) -> Result<ProviderUsage, ReadError> {
    if let Auth::Oidc { expires_at, .. } = auth
        && token_expired(*expires_at, context)
    {
        return Err(ReadError::new(
            AccountStatus::Expired,
            "Vibe login has expired",
        ));
    }

    let base = api_base.trim_end_matches('/');
    let headers = auth_headers(auth);
    let subscription = request_json(
        context.http,
        get_request(&format!("{base}/v1/billing/subscription"), headers.clone()),
    )
    .await;
    let budget = request_json(
        context.http,
        get_request(&format!("{base}/v1/billing/budget"), headers),
    )
    .await;

    let plan = subscription
        .as_ref()
        .ok()
        .and_then(|body| text(body, &["plan_name"]))
        .and_then(|name| plan_title(&name))
        .or(cached_plan);

    match (subscription, budget) {
        (_, Ok(body)) => {
            let windows = budget_windows(&body);
            let mut usage = ProviderUsage::new(None, windows).with_plan(plan);
            if usage.windows.is_empty() {
                usage.note = Some("No usage limits on this plan".to_owned());
            }
            Ok(usage)
        }
        // Keep the previous budget reading instead of publishing an empty Ready row.
        (Ok(_), Err(error)) | (Err(error), Err(_)) => Err(error),
    }
}

fn auth_headers(auth: &Auth) -> Vec<(&'static str, String)> {
    match auth {
        Auth::Oidc {
            id_token,
            organization_id,
            workspace_id,
            ..
        } => {
            let mut headers = vec![bearer(id_token), ("accept", "application/json".to_owned())];
            if let Some(organization) = organization_id {
                headers.push(("x-external-organization-id", organization.clone()));
            }
            if let Some(workspace) = workspace_id {
                headers.push(("x-external-workspace-id", workspace.clone()));
            }
            headers
        }
        Auth::ApiKey { key } => vec![bearer(key), ("accept", "application/json".to_owned())],
    }
}

fn budget_windows(body: &Value) -> Vec<UsageWindow> {
    [("Vibe", "vibe_budget"), ("API", "api_budget")]
        .into_iter()
        .filter_map(|(label, key)| {
            let block = body.get(key)?;
            let initial = number(block, &["initial_budget"])?;
            if !(initial.is_finite() && initial > 0.0) {
                return None;
            }
            let remaining = number(block, &["usage_percentage"]).and_then(remaining_from_used);
            Some(UsageWindow::new(
                label,
                remaining,
                block.get("reset_at").and_then(timestamp),
            ))
        })
        .collect()
}

fn plan_title(name: &str) -> Option<String> {
    let normalized = name.trim().to_ascii_uppercase();
    let title = match normalized.as_str() {
        "FREE" => "Free",
        "INDIVIDUAL" => "Pro",
        "EDU" => "Student",
        "TEAM" => "Team",
        other if !other.is_empty() => other,
        _ => return None,
    };
    Some(title.to_owned())
}

/// Vibe Desktop keeps its OIDC session in Electron `safeStorage`.
mod desktop {
    use super::super::chromium::{self, CookieKeys};
    use super::{DESKTOP_APP, LocalSession, parse_oidc_tokens, session_from_oidc, text};
    use crate::model::AccountStatus;
    use crate::ports::{ReadError, ReaderContext};
    use base64::Engine as _;

    /// Returns `None` when Vibe Desktop is not installed or not signed in.
    pub(super) fn session<'a>(
        context: &'a ReaderContext<'a>,
    ) -> Option<Result<LocalSession<'a>, ReadError>> {
        let directory = context.locations.config.join(DESKTOP_APP);
        let config = match context.files.read(&directory.join("config.json")) {
            Ok(config) => config?,
            Err(error) => return Some(Err(error)),
        };
        let config = serde_json::from_slice::<serde_json::Value>(&config).ok()?;
        let sealed = config.get("authOidcTokens")?;
        let organization = text(&config, &["lastOrganizationId"]);
        Some(load_session(context, &directory, sealed, organization))
    }

    fn load_session<'a>(
        context: &'a ReaderContext<'a>,
        directory: &std::path::Path,
        sealed: &serde_json::Value,
        organization: Option<String>,
    ) -> Result<LocalSession<'a>, ReadError> {
        let kind = text(sealed, &["kind"]).unwrap_or_default();
        if kind != "encrypted" {
            return Err(ReadError::new(
                AccountStatus::InvalidData,
                "Vibe Desktop credentials use an unsupported format",
            ));
        }
        let encoded = text(sealed, &["value"]).ok_or(ReadError::new(
            AccountStatus::InvalidData,
            "Vibe Desktop credentials are empty",
        ))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded.as_bytes())
            .map_err(|_| {
                ReadError::new(
                    AccountStatus::InvalidData,
                    "Vibe Desktop credentials are invalid",
                )
            })?;
        let keys = CookieKeys::load(context, DESKTOP_APP, directory)?;
        let plain = chromium::decrypt_text(&bytes, &keys)?;
        let mut tokens = parse_oidc_tokens(plain.as_bytes())?;
        if tokens.organization_id.is_none() {
            tokens.organization_id = organization;
        }
        session_from_oidc(context, tokens, "Vibe Desktop")
    }
}

#[cfg(test)]
mod tests {
    use super::{approved_api_base, budget_windows, env_value, parse_oidc_tokens, plan_title};
    use serde_json::json;

    #[test]
    fn approved_api_base_allows_only_known_mistral_hosts() {
        assert_eq!(
            approved_api_base("https://api.mistral.ai").as_deref(),
            Some("https://api.mistral.ai")
        );
        assert_eq!(
            approved_api_base("https://api.eu.mistral.ai/v1").as_deref(),
            Some("https://api.eu.mistral.ai")
        );
        assert_eq!(approved_api_base("https://evil.example/"), None);
        assert_eq!(approved_api_base("http://api.mistral.ai"), None);
        assert_eq!(approved_api_base("https://user@api.mistral.ai"), None);
    }

    #[test]
    fn plan_titles_map_known_billing_names() {
        assert_eq!(plan_title("FREE").as_deref(), Some("Free"));
        assert_eq!(plan_title("individual").as_deref(), Some("Pro"));
        assert_eq!(plan_title("EDU").as_deref(), Some("Student"));
        assert_eq!(plan_title("TEAM").as_deref(), Some("Team"));
        assert_eq!(plan_title("CUSTOM").as_deref(), Some("CUSTOM"));
        assert_eq!(plan_title("   "), None);
    }

    #[test]
    fn budget_windows_skip_missing_and_zero_allowances() {
        let body = json!({
            "vibe_budget": {
                "usage_percentage": 25.0,
                "initial_budget": 100.0,
                "reset_at": "2026-12-01T00:00:00Z"
            },
            "api_budget": {
                "usage_percentage": 10.0,
                "initial_budget": 0.0
            }
        });
        let windows = budget_windows(&body);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].label, "Vibe");
        assert_eq!(windows[0].remaining_percent, Some(75));
    }

    #[test]
    fn env_parser_reads_mistral_api_key() {
        let bytes = b"# comment\nMISTRAL_API_KEY=\"secret-key\"\nOTHER=1\n";
        assert_eq!(
            env_value(bytes, "MISTRAL_API_KEY").as_deref(),
            Some("secret-key")
        );
        assert_eq!(env_value(bytes, "MISSING"), None);
    }

    #[test]
    fn oidc_parser_requires_id_token_and_reads_tenant() {
        let tokens = parse_oidc_tokens(
            br#"{
                "id_token": "id.jwt",
                "access_token": "access",
                "expires_at": 1800000000,
                "tenant": {
                    "organization_id": "org-1",
                    "workspace_id": "ws-1"
                }
            }"#,
        )
        .unwrap();
        assert_eq!(tokens.id_token, "id.jwt");
        assert_eq!(tokens.organization_id.as_deref(), Some("org-1"));
        assert_eq!(tokens.workspace_id.as_deref(), Some("ws-1"));
        assert_eq!(tokens.expires_at, Some(1_800_000_000));
        assert!(parse_oidc_tokens(br#"{"access_token":"x"}"#).is_err());
    }

    #[test]
    fn oidc_parser_reads_desktop_v2_nested_camel_case_and_ms_expiry() {
        let tokens = parse_oidc_tokens(
            br#"{
                "version": 2,
                "tokens": {
                    "accessToken": "access",
                    "idToken": "desktop.id.jwt",
                    "expiresAt": 1800000000000,
                    "idTokenExpiresAt": 1799000000000,
                    "refreshToken": "refresh"
                }
            }"#,
        )
        .unwrap();
        assert_eq!(tokens.id_token, "desktop.id.jwt");
        assert_eq!(tokens.expires_at, Some(1_799_000_000));
        assert_eq!(tokens.organization_id, None);
    }
}
