//! `InterQuota` MCP server over stdio and authenticated Streamable HTTP.

/// MCP resource URIs (`interquota://providers`, `interquota://status/{provider}`).
pub mod resources;
mod server;
/// MCP tool bodies and shared store/provider helpers.
pub mod tools;

use std::{env, net::SocketAddr, sync::Arc};

use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, Request, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::{
    ServerHandler, ServiceExt,
    transport::{
        self,
        streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    },
};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;

pub use server::InterQuotaMcp;

/// Test helper that exercises the `list_providers` tool body.
#[must_use]
pub fn tools_list_providers_for_test() -> rmcp::model::CallToolResult {
    tools::list_providers()
}

/// Default loopback bind for Streamable HTTP.
pub const DEFAULT_HTTP_BIND: &str = "127.0.0.1:8787";

/// Environment variable for the HTTP bind address.
pub const BIND_ENV: &str = "INTERQUOTA_MCP_BIND";

/// Environment variable for the HTTP bearer token.
pub const TOKEN_ENV: &str = "INTERQUOTA_MCP_TOKEN";

/// When set to `1`, allows non-loopback HTTP binds (container deployments).
pub const ALLOW_NON_LOOPBACK_ENV: &str = "INTERQUOTA_MCP_ALLOW_NON_LOOPBACK";

/// Reads HTTP bind address and token from the environment.
///
/// Bind defaults to [`DEFAULT_HTTP_BIND`]. Token must come from [`TOKEN_ENV`]
/// and contain at least 32 characters.
///
/// # Errors
/// Returns an error when the address or token is invalid.
pub fn http_settings_from_environment() -> anyhow::Result<(SocketAddr, String)> {
    let bind = env::var(BIND_ENV)
        .unwrap_or_else(|_| DEFAULT_HTTP_BIND.to_owned())
        .parse()
        .map_err(|error| anyhow::anyhow!("{BIND_ENV} is invalid: {error}"))?;
    let token =
        env::var(TOKEN_ENV).map_err(|_| anyhow::anyhow!("{TOKEN_ENV} is required for HTTP"))?;
    if token.len() < 32 {
        anyhow::bail!("{TOKEN_ENV} must contain at least 32 characters");
    }
    Ok((bind, token))
}

/// Serves `InterQuota` tools over MCP stdio.
///
/// # Errors
/// Returns an error when the MCP transport fails.
pub async fn run_stdio() -> anyhow::Result<()> {
    run_stdio_with(InterQuotaMcp::default()).await
}

/// Serves a concrete server over MCP stdio.
///
/// # Errors
/// Returns an error when the MCP transport fails.
pub async fn run_stdio_with(server: impl ServerHandler) -> anyhow::Result<()> {
    server.serve(transport::stdio()).await?.waiting().await?;
    Ok(())
}

/// Serves `InterQuota` tools over authenticated Streamable HTTP using env settings.
///
/// # Errors
/// Returns an error when binding or serving fails.
pub async fn run_http_from_env() -> anyhow::Result<()> {
    let (bind, token) = http_settings_from_environment()?;
    run_http(InterQuotaMcp::default(), bind, token).await
}

/// Serves authenticated Streamable HTTP at `/mcp`.
///
/// # Errors
/// Returns an error when binding or serving the HTTP listener fails.
pub async fn run_http(
    server: impl ServerHandler + Clone + 'static,
    bind: SocketAddr,
    token: String,
) -> anyhow::Result<()> {
    validate_http_bind(bind)?;
    if token.len() < 32 {
        anyhow::bail!("HTTP bearer token must contain at least 32 characters");
    }
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    );
    let auth = HttpAuth {
        token: Arc::from(token),
        bound_address: bind,
    };
    let app = Router::new()
        .nest_service("/mcp", service)
        .layer(middleware::from_fn_with_state(auth, authorize_http));
    let listener = TcpListener::bind(bind).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

/// Rejects non-loopback HTTP bind addresses unless explicitly allowed.
///
/// # Errors
/// Returns an error when `bind` is not a loopback address and
/// [`ALLOW_NON_LOOPBACK_ENV`] is not set to `1`.
///
/// # Examples
///
/// ```
/// use interquota_mcp::validate_http_bind;
/// assert!(validate_http_bind("127.0.0.1:8787".parse().unwrap()).is_ok());
/// ```
pub fn validate_http_bind(bind: SocketAddr) -> anyhow::Result<()> {
    if bind.ip().is_loopback() {
        return Ok(());
    }
    if env::var(ALLOW_NON_LOOPBACK_ENV).ok().as_deref() == Some("1") {
        return Ok(());
    }
    anyhow::bail!(
        "the MCP HTTP listener must bind to loopback; set {ALLOW_NON_LOOPBACK_ENV}=1 for container binds, and terminate TLS at a reverse proxy for remote clients"
    );
}

#[derive(Clone)]
struct HttpAuth {
    token: Arc<str>,
    bound_address: SocketAddr,
}

async fn authorize_http(
    State(auth): State<HttpAuth>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let headers = request.headers();
    if !valid_bearer_token(headers, &auth.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if !safe_http_origin(headers, auth.bound_address) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

fn valid_bearer_token(headers: &HeaderMap, token: &str) -> bool {
    let expected = format!("Bearer {token}");
    let provided = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    expected.as_bytes().ct_eq(provided.as_bytes()).into()
}

fn safe_http_origin(headers: &HeaderMap, bound_address: SocketAddr) -> bool {
    if headers.contains_key(header::ORIGIN) || !bound_address.ip().is_loopback() {
        return false;
    }
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let acceptable_hosts = [
        format!("127.0.0.1:{}", bound_address.port()),
        format!("localhost:{}", bound_address.port()),
        format!("[::1]:{}", bound_address.port()),
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
        "[::1]".to_owned(),
    ];
    acceptable_hosts
        .iter()
        .any(|allowed| host.eq_ignore_ascii_case(allowed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_http_rejects_browser_origins_and_untrusted_hosts() {
        let address: SocketAddr = "127.0.0.1:8787".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "localhost:8787".parse().unwrap());
        assert!(safe_http_origin(&headers, address));
        headers.insert(header::ORIGIN, "http://localhost:8787".parse().unwrap());
        assert!(!safe_http_origin(&headers, address));
        headers.remove(header::ORIGIN);
        headers.insert(
            header::HOST,
            "localhost.attacker.test:8787".parse().unwrap(),
        );
        assert!(!safe_http_origin(&headers, address));
    }

    #[test]
    fn http_listener_rejects_non_loopback_bind_addresses() {
        // SAFETY: test process owns this environment variable for the assertion.
        unsafe {
            env::remove_var(ALLOW_NON_LOOPBACK_ENV);
        }
        assert!(validate_http_bind("127.0.0.1:8787".parse().unwrap()).is_ok());
        assert!(validate_http_bind("0.0.0.0:8787".parse().unwrap()).is_err());
        unsafe {
            env::set_var(ALLOW_NON_LOOPBACK_ENV, "1");
        }
        assert!(validate_http_bind("0.0.0.0:8787".parse().unwrap()).is_ok());
        unsafe {
            env::remove_var(ALLOW_NON_LOOPBACK_ENV);
        }
    }

    #[test]
    fn http_requires_the_exact_configured_bearer_token() {
        let mut headers = HeaderMap::new();
        assert!(!valid_bearer_token(&headers, "configured-secret"));
        headers.insert(
            header::AUTHORIZATION,
            "Bearer wrong-secret".parse().unwrap(),
        );
        assert!(!valid_bearer_token(&headers, "configured-secret"));
        headers.insert(
            header::AUTHORIZATION,
            "Bearer configured-secret".parse().unwrap(),
        );
        assert!(valid_bearer_token(&headers, "configured-secret"));
    }
}
