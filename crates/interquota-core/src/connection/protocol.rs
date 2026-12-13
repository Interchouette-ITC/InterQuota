use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::{Instant, sleep, timeout};

use crate::Provider;
use crate::ports::{HttpClient, HttpRequest, Method};
use crate::providers::{antigravity, get_request, text};

use super::ConnectionError;

const CODEX_CLIENT: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const CLAUDE_CLIENT: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const CURSOR_CLIENT: &str = "KbZUR41cY7W6zRSdpSUJ7I7mLYBKOCmB";
const KIRO_TOKEN: &str = "https://prod.us-east-1.auth.desktop.kiro.dev/oauth/token";
const CODEX_TOKEN: &str = "https://auth.openai.com/oauth/token";
const CLAUDE_TOKEN: &str = "https://platform.claude.com/v1/oauth/token";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

pub(super) enum Flow {
    Code(CodeFlow),
    Device(DeviceFlow),
    Cursor(String),
}

pub(super) struct CodeFlow {
    listener: Option<TcpListener>,
    redirect: String,
    path: &'static str,
    state: String,
    verifier: String,
}

struct DeviceConfig {
    start: &'static str,
    token: &'static str,
    client: &'static str,
    scope: &'static str,
    fallback_url: &'static str,
}

const GITHUB: DeviceConfig = DeviceConfig {
    start: "https://github.com/login/device/code",
    token: "https://github.com/login/oauth/access_token",
    client: "01ab8ac9400c4e429b23",
    scope: "read:user user:email",
    fallback_url: "https://github.com/login/device",
};

const GROK: DeviceConfig = DeviceConfig {
    start: "https://auth.x.ai/oauth2/device/code",
    token: "https://auth.x.ai/oauth2/token",
    client: "b1a00492-073a-47ea-816f-4c329264a828",
    scope: "openid profile email offline_access grok-cli:access api:access",
    fallback_url: "https://accounts.x.ai/oauth2/device",
};

pub(super) struct DeviceFlow {
    config: &'static DeviceConfig,
    code: String,
    interval: Duration,
}

pub(super) struct Start {
    pub url: String,
    pub user_code: Option<String>,
    pub flow: Flow,
    pub valid_for: Duration,
}

pub(super) async fn start(
    provider: Provider,
    http: &dyn HttpClient,
) -> Result<Start, ConnectionError> {
    match provider {
        Provider::GithubCopilot => device(&GITHUB, http).await,
        Provider::Grok => device(&GROK, http).await,
        Provider::Cursor => cursor(),
        Provider::Claude | Provider::Codex | Provider::Antigravity | Provider::Kiro => {
            code(provider)
        }
        _ => Err(ConnectionError::Unsupported),
    }
}

fn form(url: &str, fields: &[(&'static str, &str)]) -> HttpRequest {
    HttpRequest {
        method: Method::Post,
        url: url.to_owned(),
        headers: vec![("accept", "application/json".to_owned())],
        json: None,
        form: Some(
            fields
                .iter()
                .map(|(key, value)| (*key, (*value).to_owned()))
                .collect(),
        ),
    }
}

fn json_request(url: &str, value: Value) -> HttpRequest {
    HttpRequest {
        method: Method::Post,
        url: url.to_owned(),
        headers: vec![("accept", "application/json".to_owned())],
        json: Some(value),
        form: None,
    }
}

async fn device(
    config: &'static DeviceConfig,
    http: &dyn HttpClient,
) -> Result<Start, ConnectionError> {
    let mut request = form(
        config.start,
        &[("client_id", config.client), ("scope", config.scope)],
    );
    if config.client == GROK.client {
        request
            .headers
            .push(("x-grok-client-surface", "grok-build".to_owned()));
    }
    let body = exchange(http, request).await?;
    let code = text(&body, &["device_code"]).ok_or(ConnectionError::InvalidResponse)?;
    let user_code = text(&body, &["user_code"]).ok_or(ConnectionError::InvalidResponse)?;
    let url = text(&body, &["verification_uri_complete"])
        .or_else(|| text(&body, &["verification_uri"]))
        .unwrap_or_else(|| config.fallback_url.to_owned());
    let url = Url::parse(&url).map_err(|_| ConnectionError::InvalidResponse)?;
    let base = Url::parse(config.fallback_url).expect("fixed HTTPS device endpoint");
    let grok_sign_in = config.client == GROK.client
        && url.scheme() == "https"
        && url.host_str() == Some("auth.x.ai")
        && url.port().is_none();
    if (url.origin() != base.origin() && !grok_sign_in)
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(ConnectionError::InvalidResponse);
    }
    let seconds = body
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(600)
        .min(1800);
    let interval = body
        .get("interval")
        .and_then(Value::as_u64)
        .unwrap_or(5)
        .clamp(1, 60);
    Ok(Start {
        url: url.into(),
        user_code: Some(user_code),
        flow: Flow::Device(DeviceFlow {
            config,
            code,
            interval: Duration::from_secs(interval),
        }),
        valid_for: Duration::from_secs(seconds),
    })
}

fn pkce() -> Result<(String, String), ConnectionError> {
    let verifier = URL_SAFE_NO_PAD.encode(random::<32>()?);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    Ok((verifier, challenge))
}

fn random<const N: usize>() -> Result<[u8; N], ConnectionError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| ConnectionError::Random)?;
    Ok(bytes)
}

fn cursor() -> Result<Start, ConnectionError> {
    let (verifier, challenge) = pkce()?;
    let mut bytes = random::<16>()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let uuid = format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        u16::from_be_bytes([bytes[4], bytes[5]]),
        u16::from_be_bytes([bytes[6], bytes[7]]),
        u16::from_be_bytes([bytes[8], bytes[9]]),
        u64::from_be_bytes([
            0, 0, bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
        ])
    );
    Ok(Start {
        url: url(
            "https://cursor.com/loginDeepControl",
            &[
                ("uuid", &uuid),
                ("challenge", &challenge),
                ("mode", "login"),
            ],
        ),
        user_code: None,
        flow: Flow::Cursor(url(
            "https://api2.cursor.sh/auth/poll",
            &[("uuid", &uuid), ("verifier", &verifier)],
        )),
        valid_for: Duration::from_secs(300),
    })
}

fn code(provider: Provider) -> Result<Start, ConnectionError> {
    let (endpoint, client, scope, path, ports) = match provider {
        Provider::Claude => (
            "https://claude.com/cai/oauth/authorize",
            CLAUDE_CLIENT,
            "user:profile user:inference user:sessions:claude_code",
            "/oauth/code/callback",
            &[][..],
        ),
        Provider::Codex => (
            "https://auth.openai.com/oauth/authorize",
            CODEX_CLIENT,
            "openid profile email offline_access api.connectors.read api.connectors.invoke",
            "/auth/callback",
            &[1455][..],
        ),
        Provider::Antigravity => (
            "https://accounts.google.com/o/oauth2/v2/auth",
            antigravity::CLIENT_ID,
            "https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/userinfo.profile https://www.googleapis.com/auth/cclog https://www.googleapis.com/auth/experimentsandconfigs",
            "/oauth-callback",
            &[0][..],
        ),
        Provider::Kiro => (
            "https://app.kiro.dev/signin",
            "",
            "",
            "/oauth/callback",
            &[
                3128, 4649, 6588, 8008, 9091, 49153, 50153, 51153, 52153, 53153,
            ][..],
        ),
        _ => return Err(ConnectionError::Unsupported),
    };
    let (verifier, challenge) = pkce()?;
    let state = URL_SAFE_NO_PAD.encode(random::<24>()?);
    let listener = if ports.is_empty() {
        None
    } else {
        let listener = ports
            .iter()
            .find_map(|port| TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, *port)).ok())
            .ok_or(ConnectionError::CallbackPort)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| ConnectionError::CallbackPort)?;
        Some(listener)
    };
    let redirect = if let Some(listener) = &listener {
        let port = listener
            .local_addr()
            .map_err(|_| ConnectionError::CallbackPort)?
            .port();
        match provider {
            Provider::Kiro => format!("http://localhost:{port}"),
            Provider::Codex => format!("http://localhost:{port}{path}"),
            _ => format!("http://127.0.0.1:{port}{path}"),
        }
    } else {
        "https://platform.claude.com/oauth/code/callback".to_owned()
    };
    let mut params = vec![("redirect_uri", redirect.as_str()), ("state", &state)];
    if provider != Provider::Antigravity {
        params.extend([
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ]);
    }
    if provider == Provider::Kiro {
        params.push(("redirect_from", "KiroIDE"));
    } else {
        params.extend([
            ("response_type", "code"),
            ("scope", scope),
            ("client_id", client),
        ]);
    }
    match provider {
        Provider::Codex => params.push(("originator", "codex_vscode")),
        Provider::Claude => params.push(("code", "true")),
        Provider::Antigravity => params.extend([("access_type", "offline"), ("prompt", "consent")]),
        _ => {}
    }
    Ok(Start {
        url: url(endpoint, &params),
        user_code: None,
        flow: Flow::Code(CodeFlow {
            listener,
            redirect,
            path,
            state,
            verifier,
        }),
        valid_for: Duration::from_secs(if matches!(provider, Provider::Claude | Provider::Kiro) {
            600
        } else {
            300
        }),
    })
}

fn url(base: &str, fields: &[(&str, &str)]) -> String {
    let mut url = Url::parse(base).expect("fixed OAuth endpoint");
    url.query_pairs_mut().extend_pairs(fields);
    url.into()
}

impl Flow {
    pub(super) async fn complete(
        self,
        provider: Provider,
        http: &dyn HttpClient,
        deadline: Instant,
        input: Option<&str>,
    ) -> Result<Value, ConnectionError> {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(ConnectionError::Expired)?;
        timeout(remaining, async {
            match self {
                Self::Code(flow) => flow.complete(provider, http, input).await,
                Self::Device(flow) => flow.poll(http).await,
                Self::Cursor(url) => loop {
                    let response = http.send(get_request(&url, Vec::new())).await?;
                    match response.status {
                        200 if text(&response.json, &["accessToken"]).is_some()
                            || text(&response.json, &["access_token"]).is_some() =>
                        {
                            break Ok(response.json);
                        }
                        404 | 202 | 200 => sleep(Duration::from_secs(2)).await,
                        401 | 403 => break Err(ConnectionError::Denied),
                        _ => break Err(ConnectionError::InvalidResponse),
                    }
                },
            }
        })
        .await
        .map_err(|_| ConnectionError::Expired)?
    }
}

impl DeviceFlow {
    async fn poll(self, http: &dyn HttpClient) -> Result<Value, ConnectionError> {
        let mut interval = self.interval;
        loop {
            let response = http
                .send(form(
                    self.config.token,
                    &[
                        ("client_id", self.config.client),
                        ("device_code", &self.code),
                        ("grant_type", DEVICE_GRANT),
                    ],
                ))
                .await?;
            match text(&response.json, &["error"]).as_deref() {
                Some("authorization_pending") => {}
                Some("slow_down") => interval += Duration::from_secs(5),
                _ => return token_response(response),
            }
            sleep(interval).await;
        }
    }
}

impl CodeFlow {
    async fn complete(
        mut self,
        provider: Provider,
        http: &dyn HttpClient,
        input: Option<&str>,
    ) -> Result<Value, ConnectionError> {
        let (code, callback) = if let Some(listener) = self.listener.take() {
            let (code, callback) = self.receive(listener, provider == Provider::Kiro).await?;
            (code, Some(callback))
        } else {
            (
                self.manual(input.ok_or(ConnectionError::InvalidCallback)?)?,
                None,
            )
        };
        let request = match provider {
            Provider::Codex => form(
                CODEX_TOKEN,
                &[
                    ("grant_type", "authorization_code"),
                    ("client_id", CODEX_CLIENT),
                    ("code", &code),
                    ("redirect_uri", &self.redirect),
                    ("code_verifier", &self.verifier),
                ],
            ),
            Provider::Claude => json_request(
                CLAUDE_TOKEN,
                json!({
                    "grant_type": "authorization_code", "client_id": CLAUDE_CLIENT, "code": code,
                    "redirect_uri": self.redirect, "code_verifier": self.verifier, "state": self.state,
                }),
            ),
            Provider::Antigravity => form(
                GOOGLE_TOKEN,
                &[
                    ("grant_type", "authorization_code"),
                    ("client_id", antigravity::CLIENT_ID),
                    ("client_secret", antigravity::CLIENT_SECRET),
                    ("code", &code),
                    ("redirect_uri", &self.redirect),
                ],
            ),
            Provider::Kiro => {
                let callback = callback.ok_or(ConnectionError::InvalidCallback)?;
                let redirect = kiro_redirect(&self.redirect, &callback)?;
                json_request(
                    KIRO_TOKEN,
                    json!({
                        "code": code, "code_verifier": self.verifier, "redirect_uri": redirect,
                    }),
                )
            }
            _ => return Err(ConnectionError::Unsupported),
        };
        exchange(http, request).await
    }

    fn manual(&self, input: &str) -> Result<String, ConnectionError> {
        let input = input.trim();
        if let Ok(url) = Url::parse(input) {
            let expected =
                Url::parse(&self.redirect).map_err(|_| ConnectionError::InvalidCallback)?;
            if url.origin() != expected.origin() || url.path() != self.path {
                return Err(ConnectionError::InvalidCallback);
            }
            return self.callback(&url);
        }
        let (code, state) = input
            .split_once('#')
            .map_or((input, None), |(code, state)| (code, Some(state)));
        if state.is_some_and(|state| state != self.state)
            || code.is_empty()
            || !code
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte))
        {
            return Err(ConnectionError::InvalidCallback);
        }
        Ok(code.to_owned())
    }

    fn callback(&self, url: &Url) -> Result<String, ConnectionError> {
        let get = |key| {
            url.query_pairs()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.into_owned())
        };
        let state = get("state");
        if state.as_deref().or_else(|| url.fragment()) != Some(&self.state) {
            return Err(ConnectionError::InvalidCallback);
        }
        if get("error").is_some() {
            return Err(ConnectionError::Denied);
        }
        let code = get("code")
            .filter(|code| !code.is_empty())
            .ok_or(ConnectionError::InvalidCallback)?;
        Ok(code)
    }

    async fn receive(
        &self,
        listener: TcpListener,
        variable_path: bool,
    ) -> Result<(String, Url), ConnectionError> {
        let listener = tokio::net::TcpListener::from_std(listener)
            .map_err(|_| ConnectionError::CallbackPort)?;
        loop {
            let (mut stream, _) = listener
                .accept()
                .await
                .map_err(|_| ConnectionError::CallbackPort)?;
            let Ok(Some(target)) =
                timeout(Duration::from_secs(2), request_target(&mut stream)).await
            else {
                continue;
            };
            let Ok(url) = Url::parse(&format!("http://localhost{target}")) else {
                continue;
            };
            if !variable_path && url.path() != self.path {
                send_browser_response(&mut stream, false).await;
                continue;
            }
            let result = self.callback(&url);
            send_browser_response(&mut stream, result.is_ok()).await;
            if !matches!(result, Err(ConnectionError::InvalidCallback)) {
                return result.map(|code| (code, url));
            }
        }
    }
}

fn kiro_redirect(base: &str, callback: &Url) -> Result<String, ConnectionError> {
    let mut redirect = Url::parse(base).map_err(|_| ConnectionError::InvalidCallback)?;
    redirect.set_path(callback.path());
    if let Some((_, login)) = callback
        .query_pairs()
        .find(|(name, _)| matches!(name.as_ref(), "login_option" | "loginOption"))
    {
        redirect
            .query_pairs_mut()
            .append_pair("login_option", &login.to_ascii_lowercase());
    }
    Ok(redirect.into())
}

async fn request_target(stream: &mut tokio::net::TcpStream) -> Option<String> {
    let mut buffer = [0; 1024];
    let mut request = Vec::new();
    while request.len() < 8192 {
        let length = stream.read(&mut buffer).await.ok()?;
        if length == 0 {
            return None;
        }
        request.extend_from_slice(&buffer[..length]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            let line = std::str::from_utf8(&request).ok()?.lines().next()?;
            let mut fields = line.split_whitespace();
            if fields.next()? == "GET" {
                return fields
                    .next()
                    .filter(|target| target.starts_with('/') && !target.starts_with("//"))
                    .map(str::to_owned);
            }
            return None;
        }
    }
    None
}

async fn send_browser_response(stream: &mut tokio::net::TcpStream, success: bool) {
    let (status, body) = if success {
        ("200 OK", "Return to InterQuota to finish connecting.")
    } else {
        (
            "400 Bad Request",
            "InterQuota could not accept this callback.",
        )
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = timeout(
        Duration::from_secs(1),
        stream.write_all(response.as_bytes()),
    )
    .await;
}

async fn exchange(http: &dyn HttpClient, request: HttpRequest) -> Result<Value, ConnectionError> {
    token_response(http.send(request).await?)
}

fn token_response(response: crate::ports::HttpResponse) -> Result<Value, ConnectionError> {
    match text(&response.json, &["error"]).as_deref() {
        Some("access_denied" | "authorization_declined" | "invalid_grant") => {
            Err(ConnectionError::Denied)
        }
        Some("expired_token" | "expired_device_code") => Err(ConnectionError::Expired),
        None if matches!(response.status, 401 | 403) => Err(ConnectionError::Denied),
        None if (200..300).contains(&response.status) => Ok(response.json),
        _ => Err(ConnectionError::InvalidResponse),
    }
}

pub(super) async fn refresh(
    provider: Provider,
    http: &dyn HttpClient,
    token: &str,
) -> Result<Value, ConnectionError> {
    let grant = "refresh_token";
    let request = match provider {
        Provider::Codex => form(
            CODEX_TOKEN,
            &[
                ("grant_type", grant),
                ("client_id", CODEX_CLIENT),
                ("refresh_token", token),
            ],
        ),
        Provider::Claude => json_request(
            CLAUDE_TOKEN,
            json!({"grant_type": grant, "client_id": CLAUDE_CLIENT, "refresh_token": token}),
        ),
        Provider::Antigravity => form(
            GOOGLE_TOKEN,
            &[
                ("grant_type", grant),
                ("client_id", antigravity::CLIENT_ID),
                ("client_secret", antigravity::CLIENT_SECRET),
                ("refresh_token", token),
            ],
        ),
        Provider::Cursor => json_request(
            "https://api2.cursor.sh/oauth/token",
            json!({"grant_type": grant, "client_id": CURSOR_CLIENT, "refresh_token": token}),
        ),
        Provider::Grok => form(
            GROK.token,
            &[
                ("grant_type", grant),
                ("client_id", GROK.client),
                ("refresh_token", token),
            ],
        ),
        Provider::Kiro => json_request(
            "https://prod.us-east-1.auth.desktop.kiro.dev/refreshToken",
            json!({"refreshToken": token}),
        ),
        _ => return Err(ConnectionError::Unsupported),
    };
    exchange(http, request).await
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
