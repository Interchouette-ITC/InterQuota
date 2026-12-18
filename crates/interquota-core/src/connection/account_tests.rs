use std::sync::Mutex;

use base64::Engine;
use serde_json::json;

use super::*;
use crate::ports::{
    Clock, ExternalSecrets, FileAccess, HttpResponse, Locations, ReaderContext, ReaderFuture,
};
use std::path::{Path, PathBuf};

/// Answers by URL prefix in any order; unknown URLs return 404.
struct MockHttp {
    replies: Vec<(&'static str, Value)>,
    calls: Mutex<Vec<String>>,
}

impl MockHttp {
    fn new(replies: impl IntoIterator<Item = (&'static str, Value)>) -> Self {
        Self {
            replies: replies.into_iter().collect(),
            calls: Mutex::default(),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl HttpClient for MockHttp {
    fn send(&self, request: HttpRequest) -> ReaderFuture<'_, Result<HttpResponse, ReadError>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(request.url.clone());
            let reply = self
                .replies
                .iter()
                .find(|(url, _)| request.url.starts_with(url));
            Ok(HttpResponse {
                status: if reply.is_some() { 200 } else { 404 },
                json: reply.map_or(Value::Null, |(_, body)| body.clone()),
                challenge: false,
            })
        })
    }
}

fn jwt(claims: &Value) -> String {
    let body = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.to_string());
    format!("e30.{body}.signature")
}

fn credential(access: &str) -> Credential {
    Credential {
        access: access.to_owned(),
        refresh: None,
        expires: None,
        scope: None,
    }
}

#[test]
fn credentials_read_nested_data_and_each_expiry_form() {
    let now = 1_000;
    let wrapped = json!({"data": {"accessToken": "a", "refreshToken": "r", "expiresIn": 60}});
    let credential = Credential::from_response(&wrapped, now).unwrap();
    assert_eq!(credential.access, "a");
    assert_eq!(credential.refresh.as_deref(), Some("r"));
    assert_eq!(credential.expires, Some(1_060));

    let at = json!({"access_token": "a", "expires_at": 5_000});
    assert_eq!(
        Credential::from_response(&at, now).unwrap().expires,
        Some(5_000)
    );

    let from_jwt = json!({"access_token": jwt(&json!({"exp": 7_000}))});
    assert_eq!(
        Credential::from_response(&from_jwt, now).unwrap().expires,
        Some(7_000)
    );

    assert!(matches!(
        Credential::from_response(&json!({"token": "a"}), now),
        Err(ConnectionError::InvalidResponse)
    ));
}

#[tokio::test]
async fn antigravity_uses_the_lowercased_google_email_as_identity() {
    let http = MockHttp::new([(
        "https://www.googleapis.com/oauth2/v2/userinfo",
        json!({"email": "Me@Example.com", "id": "google-id"}),
    )]);
    let mut credentials = credential("token");
    let identity = identify(Provider::Antigravity, &http, &json!({}), &mut credentials)
        .await
        .unwrap();
    assert_eq!(identity.id, account_id(&["me@example.com"]));
    assert_eq!(identity.label, "Me@Example.com");
}

#[tokio::test]
async fn cursor_asks_for_the_email_only_when_the_sign_in_lacks_one() {
    let access = jwt(&json!({"sub": "auth0|user_123"}));
    let http = MockHttp::new([(
        "https://api2.cursor.sh/aiserver.v1.AuthService/GetUserMeta",
        json!({"email": "dev@example.com"}),
    )]);
    let identity = identify(
        Provider::Cursor,
        &http,
        &json!({}),
        &mut credential(&access),
    )
    .await
    .unwrap();
    assert_eq!(identity.id, account_id(&["user_123"]));
    assert_eq!(identity.label, "dev@example.com");
    assert_eq!(http.calls().len(), 1);

    let quiet = MockHttp::new([]);
    let response = json!({"authId": "signed@example.com"});
    let identity = identify(
        Provider::Cursor,
        &quiet,
        &response,
        &mut credential(&access),
    )
    .await
    .unwrap();
    assert_eq!(identity.label, "signed@example.com");
    assert_eq!(quiet.calls(), Vec::<String>::new());
}

#[tokio::test]
async fn grok_scopes_the_identity_and_label_to_the_team() {
    let http = MockHttp::new([(
        "https://cli-chat-proxy.grok.com/v1/user",
        json!({"email": "me@x.ai", "principalId": "p-1", "teamId": "team-abcdefghij"}),
    )]);
    let identity = identify(Provider::Grok, &http, &json!({}), &mut credential("token"))
        .await
        .unwrap();
    assert_eq!(identity.id, account_id(&["p-1", "team-abcdefghij"]));
    assert_eq!(identity.label, "me@x.ai · …cdefghij");
}

#[tokio::test]
async fn grok_falls_back_to_token_claims_and_a_provider_label() {
    let access = jwt(&json!({"sub": "subject-1"}));
    let http = MockHttp::new([]);
    let identity = identify(Provider::Grok, &http, &json!({}), &mut credential(&access))
        .await
        .unwrap();
    let id = account_id(&["subject-1", ""]);
    assert_eq!(
        identity.label,
        format!("Grok · {}", crate::providers::short_scope(&id))
    );
    assert_eq!(identity.id, id);
}

#[tokio::test]
async fn kiro_keeps_the_profile_arn_as_the_usage_scope() {
    let arn = "arn:aws:codewhisperer:us-east-1:1:profile/PROFILE1";
    let response = json!({"profileArn": arn, "email": "me@example.com"});
    let mut credentials = credential("token");
    let identity = identify(
        Provider::Kiro,
        &MockHttp::new([]),
        &response,
        &mut credentials,
    )
    .await
    .unwrap();
    assert_eq!(identity.id, account_id(&[arn]));
    assert_eq!(identity.label, "me@example.com · PROFILE1");
    assert_eq!(credentials.scope.as_deref(), Some(arn));
}

#[tokio::test]
async fn identity_errors_distinguish_unsupported_and_unknown_accounts() {
    let http = MockHttp::new([]);
    assert!(matches!(
        identify(Provider::Kimi, &http, &json!({}), &mut credential("token")).await,
        Err(ConnectionError::Unsupported)
    ));
    assert!(matches!(
        identify(
            Provider::Antigravity,
            &http,
            &json!({}),
            &mut credential("token")
        )
        .await,
        Err(ConnectionError::UnknownIdentity)
    ));
}

#[test]
fn scope_labels_combine_whatever_is_known() {
    let label = || Some("me@example.com".to_owned());
    assert_eq!(
        scope_label(label(), Some("org-123456789")).as_deref(),
        Some("me@example.com · …23456789")
    );
    assert_eq!(scope_label(label(), None), label());
    assert_eq!(scope_label(None, Some("org")).as_deref(), Some("org"));
    assert_eq!(scope_label(None, None), None);
}

#[test]
fn opencode_keys_get_a_stable_fingerprint_label() {
    let identity = key_identity("secret-key");
    assert_eq!(identity.id, account_id(&["secret-key"]));
    assert!(identity.label.starts_with("OpenCode Go key · …"));
    assert!(!identity.label.contains("secret-key"));
}

struct Nothing;

impl FileAccess for Nothing {
    fn read(&self, _path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(None)
    }

    fn list(&self, _path: &Path) -> Result<Vec<PathBuf>, ReadError> {
        Ok(Vec::new())
    }

    fn read_kiro_token(&self, _path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(None)
    }
}

impl ExternalSecrets for Nothing {
    fn lookup(&self, _service: &str, _account: &str) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(None)
    }
}

impl Clock for Nothing {
    fn unix_seconds(&self) -> i64 {
        1_000
    }
}

#[tokio::test]
async fn usage_reaches_each_provider_and_reports_unusable_credentials() {
    let http = MockHttp::new([]);
    let locations = Locations::from_home(PathBuf::from("/nonexistent"));
    let context = ReaderContext {
        files: &Nothing,
        http: &http,
        clock: &Nothing,
        external: &Nothing,
        locations: &locations,
    };
    let credentials = credential("token");
    for provider in [
        Provider::GithubCopilot,
        Provider::Codex,
        Provider::Claude,
        Provider::Antigravity,
        Provider::Cursor,
        Provider::Grok,
        Provider::OpencodeGo,
    ] {
        assert!(
            credentials.usage(provider, &context).await.is_err(),
            "{provider:?}"
        );
    }
    let kiro = credentials
        .usage(Provider::Kiro, &context)
        .await
        .unwrap_err();
    assert_eq!(kiro.message, "Kiro profile ARN is absent");
    let kimi = credentials
        .usage(Provider::Kimi, &context)
        .await
        .unwrap_err();
    assert_eq!(kimi.message, "Kimi uses local sign-in");
    let mistral = credentials
        .usage(Provider::Mistral, &context)
        .await
        .unwrap_err();
    assert_eq!(mistral.message, "Mistral uses local sign-in");
}

#[tokio::test]
async fn codex_identity_is_scoped_to_the_chatgpt_account_and_organization() {
    let id_token = jwt(&json!({
        "sub": "user-1",
        "email": "me@example.com",
        "https://api.openai.com/auth": {
            "chatgpt_account_id": "account-1",
            "chatgpt_organization_id": "org-123456789"
        }
    }));
    let mut credentials = credential("token");
    let identity = identify(
        Provider::Codex,
        &MockHttp::new([]),
        &json!({"id_token": id_token}),
        &mut credentials,
    )
    .await
    .unwrap();
    assert_eq!(
        identity.id,
        account_id(&["user-1", "account-1", "org-123456789"])
    );
    assert_eq!(identity.label, "me@example.com · …23456789");
    assert_eq!(credentials.scope.as_deref(), Some("account-1"));
}

#[tokio::test]
async fn claude_identity_falls_back_to_the_token_response_account() {
    let response = json!({
        "account": {"email_address": "me@example.com"},
        "organization": {"uuid": "org-1"}
    });
    let identity = identify(
        Provider::Claude,
        &MockHttp::new([]),
        &response,
        &mut credential("token"),
    )
    .await
    .unwrap();
    assert_eq!(identity.id, account_id(&["me@example.com", "org-1"]));
    assert_eq!(identity.label, "me@example.com · org-1");
}

#[test]
fn every_provider_has_a_display_name() {
    for provider in [
        Provider::GithubCopilot,
        Provider::Codex,
        Provider::Claude,
        Provider::Antigravity,
        Provider::Cursor,
        Provider::Grok,
        Provider::Kiro,
        Provider::OpencodeGo,
        Provider::Kimi,
        Provider::Mistral,
    ] {
        assert_eq!(
            crate::display::provider_name(provider),
            provider.display_name()
        );
        assert_ne!(provider.display_name(), "");
    }
}
