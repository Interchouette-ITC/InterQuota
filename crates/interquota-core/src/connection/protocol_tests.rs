use std::collections::VecDeque;
use std::sync::Mutex;

use super::*;
use crate::ports::{HttpResponse, ReadError, ReaderFuture};

struct MockHttp(Mutex<VecDeque<Expected>>);

struct Expected {
    url: &'static str,
    status: u16,
    body: Value,
}

impl MockHttp {
    fn new(replies: impl IntoIterator<Item = (&'static str, u16, Value)>) -> Self {
        Self(Mutex::new(
            replies
                .into_iter()
                .map(|(url, status, body)| Expected { url, status, body })
                .collect(),
        ))
    }
}

impl HttpClient for MockHttp {
    fn send(&self, request: HttpRequest) -> ReaderFuture<'_, Result<HttpResponse, ReadError>> {
        Box::pin(async move {
            let expected = self
                .0
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected HTTP call");
            assert!(request.url.starts_with(expected.url));
            if let Some(fields) = request.form {
                assert!(
                    fields
                        .iter()
                        .any(|(key, value)| { *key == "client_id" && !value.is_empty() })
                );
            }
            Ok(HttpResponse {
                status: expected.status,
                json: expected.body,
                challenge: false,
            })
        })
    }
}

#[tokio::test]
async fn github_device_flow_exchanges_code() {
    let mock = MockHttp::new([
        (
            GITHUB.start,
            200,
            json!({
                "device_code": "private-device-code", "user_code": "ABCD-EFGH",
                "verification_uri": GITHUB.fallback_url, "expires_in": 900, "interval": 5
            }),
        ),
        (GITHUB.token, 200, json!({"access_token":"github-fixture"})),
    ]);
    let start = start(Provider::GithubCopilot, &mock).await.unwrap();
    assert_eq!(start.user_code.as_deref(), Some("ABCD-EFGH"));
    let token = start
        .flow
        .complete(
            Provider::GithubCopilot,
            &mock,
            Instant::now() + start.valid_for,
            None,
        )
        .await
        .unwrap();
    assert_eq!(token["access_token"], "github-fixture");
}

#[tokio::test]
async fn grok_device_denial_and_expiry_are_distinct() {
    for (response, expires) in [("access_denied", false), ("authorization_pending", true)] {
        let mock = MockHttp::new([
            (
                GROK.start,
                200,
                json!({
                    "device_code": "fixture", "user_code": "ABCDEFGH",
                    "verification_uri_complete":"https://accounts.x.ai/oauth2/device?user_code=ABCDEFGH"
                }),
            ),
            (GROK.token, 400, json!({"error":response})),
        ]);
        let start = start(Provider::Grok, &mock).await.unwrap();
        let error = start
            .flow
            .complete(
                Provider::Grok,
                &mock,
                Instant::now() + Duration::from_millis(25),
                None,
            )
            .await
            .unwrap_err();
        assert!(if expires {
            matches!(error, ConnectionError::Expired)
        } else {
            matches!(error, ConnectionError::Denied)
        });
    }
}

#[tokio::test]
async fn invalid_device_browser_origin_is_rejected() {
    let mock = MockHttp::new([(
        GROK.start,
        200,
        json!({
            "device_code":"private-fixture","user_code":"ABCD",
            "verification_uri":"https://other.invalid/device"
        }),
    )]);
    assert!(matches!(
        start(Provider::Grok, &mock).await,
        Err(ConnectionError::InvalidResponse)
    ));
}

#[tokio::test]
async fn cursor_poll_url_uses_same_challenge_pair_and_returns_tokens() {
    let mock = MockHttp::new([(
        "https://api2.cursor.sh/auth/poll?",
        200,
        json!({"accessToken":"cursor-fixture"}),
    )]);
    let start = start(Provider::Cursor, &mock).await.unwrap();
    let Flow::Cursor(poll) = &start.flow else {
        panic!("expected Cursor polling")
    };
    let poll = Url::parse(poll).unwrap();
    let start_url = Url::parse(&start.url).unwrap();
    let param = |url: &Url, key| {
        url.query_pairs()
            .find(|(name, _)| name == key)
            .unwrap()
            .1
            .into_owned()
    };
    assert_eq!(param(&poll, "uuid"), param(&start_url, "uuid"));
    assert_eq!(
        param(&start_url, "challenge"),
        URL_SAFE_NO_PAD.encode(Sha256::digest(param(&poll, "verifier")))
    );
    let response = start
        .flow
        .complete(
            Provider::Cursor,
            &mock,
            Instant::now() + start.valid_for,
            None,
        )
        .await
        .unwrap();
    assert_eq!(response["accessToken"], "cursor-fixture");
}

#[tokio::test]
async fn loopback_rejects_bad_state_then_accepts_a_valid_google_callback() {
    let mock = MockHttp::new([(GOOGLE_TOKEN, 200, json!({"access_token":"google-fixture"}))]);
    let start = start(Provider::Antigravity, &mock).await.unwrap();
    let authorize = Url::parse(&start.url).unwrap();
    let params: std::collections::HashMap<_, _> = authorize.query_pairs().into_owned().collect();
    let redirect = Url::parse(&params["redirect_uri"]).unwrap();
    let port = redirect.port().unwrap();
    let bad = format!("{}?code=fixture&state=bad", redirect.path());
    let good = format!("{}?code=fixture&state={}", redirect.path(), params["state"]);
    let browser = async {
        assert!(send_callback(port, &bad).await.starts_with("HTTP/1.1 400"));
        assert!(send_callback(port, &good).await.starts_with("HTTP/1.1 200"));
    };
    let completion = start.flow.complete(
        Provider::Antigravity,
        &mock,
        Instant::now() + start.valid_for,
        None,
    );
    let ((), response) = tokio::join!(browser, completion);
    assert_eq!(response.unwrap()["access_token"], "google-fixture");
}

async fn send_callback(port: u16, path: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

#[test]
fn kiro_redirect_keeps_the_returned_path_and_login_option() {
    let location =
        Url::parse("http://localhost:3128/login/provider?loginOption=GitHub&code=secret").unwrap();
    let redirect = kiro_redirect("http://localhost:3128", &location).unwrap();
    assert_eq!(
        redirect,
        "http://localhost:3128/login/provider?login_option=github"
    );
}

#[test]
fn browser_codes_are_scoped_to_the_current_attempt() {
    let Flow::Code(flow) = code(Provider::Claude).unwrap().flow else {
        panic!("expected code exchange")
    };
    assert!(matches!(
        flow.manual("code#bad"),
        Err(ConnectionError::InvalidCallback)
    ));
    assert!(matches!(
        flow.manual("https://wrong.invalid/oauth/code/callback?code=code"),
        Err(ConnectionError::InvalidCallback)
    ));
    let callback = format!("{}?code=code&state={}", flow.redirect, flow.state);
    assert_eq!(flow.manual(&callback).unwrap(), "code");
}

#[tokio::test]
async fn codex_exchanges_a_loopback_code_with_the_chatgpt_callback() {
    let mock = MockHttp::new([(CODEX_TOKEN, 200, json!({"access_token":"codex-fixture"}))]);
    assert_eq!(
        exchange_loopback(
            Provider::Codex,
            "/auth/callback",
            "code=code&state=state",
            &mock
        )
        .await
        .unwrap()["access_token"],
        "codex-fixture",
    );
}

#[tokio::test]
async fn kiro_exchanges_a_callback_from_the_selected_login_provider() {
    let mock = MockHttp::new([(
        KIRO_TOKEN,
        200,
        json!({"data":{"accessToken":"kiro-fixture"}}),
    )]);
    assert_eq!(
        exchange_loopback(
            Provider::Kiro,
            "/oauth/github",
            "code=code&state=state&loginOption=GitHub",
            &mock
        )
        .await
        .unwrap()["data"]["accessToken"],
        "kiro-fixture",
    );
}

async fn exchange_loopback(
    provider: Provider,
    path: &'static str,
    query: &str,
    mock: &MockHttp,
) -> Result<Value, ConnectionError> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let callback = format!("{path}?{query}");
    let target = if provider == Provider::Kiro { "" } else { path };
    let flow = Flow::Code(CodeFlow {
        listener: Some(listener),
        redirect: format!("http://localhost:{port}{target}"),
        path: "/auth/callback",
        state: "state".to_owned(),
        verifier: "verifier".to_owned(),
    });
    let completed = flow.complete(
        provider,
        mock,
        Instant::now() + Duration::from_secs(2),
        None,
    );
    let (browser, response) = tokio::join!(send_callback(port, &callback), completed);
    assert!(browser.starts_with("HTTP/1.1 200"));
    response
}

#[tokio::test]
async fn refresh_uses_each_provider_token_endpoint() {
    for (provider, endpoint) in [
        (Provider::Codex, CODEX_TOKEN),
        (Provider::Claude, CLAUDE_TOKEN),
        (Provider::Antigravity, GOOGLE_TOKEN),
        (Provider::Cursor, "https://api2.cursor.sh/oauth/token"),
        (Provider::Grok, GROK.token),
        (
            Provider::Kiro,
            "https://prod.us-east-1.auth.desktop.kiro.dev/refreshToken",
        ),
    ] {
        let mock = MockHttp::new([(endpoint, 200, json!({"access_token":"renewed"}))]);
        let renewed = refresh(provider, &mock, "refresh").await.unwrap();
        assert_eq!(renewed["access_token"], "renewed", "{provider:?}");
    }
    assert!(matches!(
        refresh(Provider::GithubCopilot, &MockHttp::new([]), "refresh").await,
        Err(ConnectionError::Unsupported)
    ));
    assert!(matches!(
        start(Provider::Kimi, &MockHttp::new([])).await,
        Err(ConnectionError::Unsupported)
    ));
    assert!(matches!(
        start(Provider::Mistral, &MockHttp::new([])).await,
        Err(ConnectionError::Unsupported)
    ));
}

#[test]
fn token_errors_map_to_denied_expired_or_invalid() {
    let reply = |status, json| HttpResponse {
        status,
        json,
        challenge: false,
    };
    assert!(matches!(
        token_response(reply(400, json!({"error":"expired_token"}))),
        Err(ConnectionError::Expired)
    ));
    assert!(matches!(
        token_response(reply(401, Value::Null)),
        Err(ConnectionError::Denied)
    ));
    assert!(matches!(
        token_response(reply(400, json!({"error":"server_error"}))),
        Err(ConnectionError::InvalidResponse)
    ));
    assert!(matches!(
        token_response(reply(500, Value::Null)),
        Err(ConnectionError::InvalidResponse)
    ));
}
