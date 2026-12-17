use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
#[cfg(target_os = "linux")]
use interquota_core::adapters::OsExternalSecrets;
use interquota_core::adapters::{OsFiles, OsSecrets, ReqwestHttp, SystemClock, system_locations};
use interquota_core::model::{
    Account, AccountSource, AccountStatus, Provider, Reading, UsageWindow, remaining_from_ratio,
    remaining_from_used,
};
use interquota_core::ports::{
    ChromiumCookie, Clock, ExternalSecrets, FileAccess, HttpClient, HttpRequest, HttpResponse,
    Locations, Method, ReadError, ReaderContext, ReaderFuture, SecretStore,
};
use interquota_core::providers::local_reader;
use interquota_core::service::{ServiceError, UsageService};
use interquota_core::store::{Repository, SqliteStore, StoreError};
use serde_json::{Value, json};

#[derive(Default)]
struct Files {
    items: HashMap<PathBuf, Vec<u8>>,
    kiro: Option<Vec<u8>>,
    cookies: HashMap<PathBuf, ChromiumCookie>,
    cursor: Option<Value>,
    opencode: Vec<Value>,
}
impl Files {
    fn add(&mut self, path: impl Into<PathBuf>, value: &Value) {
        self.items
            .insert(path.into(), serde_json::to_vec(value).unwrap());
    }
}
impl FileAccess for Files {
    fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(self.items.get(path).cloned())
    }
    fn list(&self, path: &Path) -> Result<Vec<PathBuf>, ReadError> {
        Ok(self
            .items
            .keys()
            .filter(|item| item.parent() == Some(path))
            .cloned()
            .collect())
    }
    fn read_kiro_token(&self, _: &Path) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(self.kiro.clone())
    }
    fn read_cursor_auth(&self, _: &Path) -> Result<Option<Value>, ReadError> {
        Ok(self.cursor.clone())
    }
    fn read_opencode_credentials(&self, path: &Path) -> Result<Vec<Value>, ReadError> {
        assert_eq!(
            path,
            Path::new("/fixture/.local/share/opencode/opencode.db")
        );
        Ok(self.opencode.clone())
    }
    fn read_chromium_cookie(
        &self,
        path: &Path,
        hosts: &[&str],
        name: &str,
    ) -> Result<Option<ChromiumCookie>, ReadError> {
        assert_eq!(name, "sessionKey");
        Ok(self
            .cookies
            .get(path)
            .filter(|cookie| hosts.contains(&cookie.host.as_str()))
            .cloned())
    }
}

#[cfg(target_os = "linux")]
#[test]
fn os_files_rejects_a_stream_larger_than_its_reported_size() {
    let error = OsFiles.read(Path::new("/dev/zero")).unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
    assert_eq!(error.message, "local file exceeds the size limit");
}

#[derive(Clone)]
struct Reply {
    status: u16,
    body: Value,
    challenge: bool,
}
#[derive(Default)]
struct Http {
    replies: HashMap<String, Reply>,
    calls: Mutex<Vec<RecordedRequest>>,
}
type RecordedRequest = (String, Vec<(&'static str, String)>);
impl Http {
    fn answer(&mut self, url: &str, body: Value) {
        self.replies.insert(
            url.to_owned(),
            Reply {
                status: 200,
                body,
                challenge: false,
            },
        );
    }
}
impl HttpClient for Http {
    fn send(&self, request: HttpRequest) -> ReaderFuture<'_, Result<HttpResponse, ReadError>> {
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push((request.url.clone(), request.headers));
            let reply = self.replies.get(&request.url).expect("unexpected request");
            Ok(HttpResponse {
                status: reply.status,
                json: reply.body.clone(),
                challenge: reply.challenge,
            })
        })
    }
}

#[cfg(target_os = "linux")]
#[test]
fn os_credentials_report_an_unavailable_isolated_service() {
    if std::env::var_os("INTERQUOTA_TEST_UNAVAILABLE_KEYRING_CHILD").is_some() {
        let error = OsExternalSecrets
            .lookup("isolated-test", "alice")
            .unwrap_err();
        assert_eq!(error.status, AccountStatus::Unavailable);
        assert_eq!(
            OsSecrets.get(Provider::Codex, "alice").unwrap_err().status,
            AccountStatus::Unavailable
        );
        assert_eq!(
            OsSecrets
                .put(Provider::Codex, "alice", "test")
                .unwrap_err()
                .status,
            AccountStatus::Unavailable
        );
        assert_eq!(
            OsSecrets
                .delete(Provider::Codex, "alice")
                .unwrap_err()
                .status,
            AccountStatus::Unavailable
        );
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "os_credentials_report_an_unavailable_isolated_service",
        ])
        .env("INTERQUOTA_TEST_UNAVAILABLE_KEYRING_CHILD", "1")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/interquota-test-bus",
        )
        .output()
        .unwrap();
    assert!(output.status.success(), "child test failed: {output:?}");
}

struct Time;
impl Clock for Time {
    fn unix_seconds(&self) -> i64 {
        1_700_000_000
    }
}
#[derive(Default)]
struct External {
    items: HashMap<(String, String), Vec<u8>>,
    error: Option<ReadError>,
    safe_storage: HashMap<String, Vec<u8>>,
}
impl ExternalSecrets for External {
    fn safe_storage_password(&self, application: &str) -> Result<Option<Vec<u8>>, ReadError> {
        Ok(self.safe_storage.get(application).cloned())
    }
    fn lookup(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, ReadError> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        Ok(self
            .items
            .get(&(service.to_owned(), account.to_owned()))
            .cloned())
    }
}
struct Fixture {
    files: Files,
    http: Http,
    external: External,
    locations: Locations,
    clock: Time,
}
impl Fixture {
    fn new() -> Self {
        Self {
            files: Files::default(),
            http: Http::default(),
            external: External::default(),
            locations: Locations::from_home(PathBuf::from("/fixture")),
            clock: Time,
        }
    }
    fn context(&self) -> ReaderContext<'_> {
        ReaderContext {
            files: &self.files,
            http: &self.http,
            external: &self.external,
            locations: &self.locations,
            clock: &self.clock,
        }
    }
    async fn read(&self, provider: Provider) -> interquota_core::providers::ProviderUsage {
        local_reader(provider)
            .unwrap()
            .read(&self.context())
            .await
            .unwrap()
    }
}
fn jwt(body: &Value) -> String {
    format!(
        "a.{}.b",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(body.to_string())
    )
}

#[tokio::test]
async fn kimi_distinguishes_signed_out_from_invalid_expiry() {
    let mut fixture = Fixture::new();
    let path = "/fixture/.kimi-code/credentials/kimi-code.json";
    for (auth, expected) in [
        (
            json!({ "access_token": "private" }),
            AccountStatus::InvalidData,
        ),
        (
            json!({ "access_token": "private", "expires_at": 0 }),
            AccountStatus::InvalidData,
        ),
        (
            json!({ "access_token": "", "expires_at": 0 }),
            AccountStatus::Missing,
        ),
        (
            json!({ "access_token": "private", "expires_at": 1_600_000_000 }),
            AccountStatus::Expired,
        ),
    ] {
        fixture.files.add(path, &auth);
        let error = local_reader(Provider::Kimi)
            .unwrap()
            .read(&fixture.context())
            .await
            .unwrap_err();
        assert_eq!(error.status, expected);
    }
}

#[tokio::test]
async fn kiro_handles_credit_aliases_and_missing_consumption() {
    let mut fixture = Fixture::new();
    fixture.files.kiro = Some(serde_json::to_vec(&json!({
        "access_token": "private", "profile_arn": "arn:aws:codewhisperer:us-east-1:123:profile/one"
    })).unwrap());
    let url = "https://q.us-east-1.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn=arn%3Aaws%3Acodewhisperer%3Aus-east-1%3A123%3Aprofile%2Fone&resourceType=AGENTIC_REQUEST&isEmailRequired=true";
    fixture.http.answer(
        url,
        json!({ "usageBreakdownList": [{
        "type": "CREDIT", "totalCredits": 200, "displayName": "Credits"
    }] }),
    );
    let usage = fixture.read(Provider::Kiro).await;
    assert_eq!(usage.windows[0].remaining_percent, Some(100));
    assert_eq!(usage.label.as_deref(), Some("Credits"));
}

#[tokio::test]
async fn grok_uses_fallback_reset_and_reports_nonpositive_allocation() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.grok/auth.json",
        &json!({ "account": { "key": "private" } }),
    );
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({ "config": {
            "currentPeriod": { "end": "invalid" },
            "billingPeriodEnd": "2027-01-01T00:00:00Z",
            "monthlyLimit": { "val": -1 }
        } }),
    );
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing?format=credits",
        json!({"config": {}}),
    );
    fixture.http.answer(
        "https://grok.com/rest/subscriptions",
        json!({"subscriptions": []}),
    );
    let usage = fixture.read(Provider::Grok).await;
    assert_eq!(usage.windows[0].resets_at, Some(1_798_761_600));
    assert_eq!(usage.note.as_deref(), Some("No credit allocation"));
    assert_eq!(usage.plan.as_deref(), Some("Free"));
}

#[tokio::test]
async fn kiro_keeps_cli_token_and_profile_in_the_same_account_scope() {
    let mut fixture = Fixture::new();
    fixture.files.kiro = Some(
        serde_json::to_vec(&json!({
            "access_token": "cli-token",
            "profile_arn": "arn:aws:codewhisperer:us-east-1:123:profile/cli"
        }))
        .unwrap(),
    );
    fixture.files.add(
        "/fixture/.config/Kiro/User/globalStorage/kiro.kiroagent/profile.json",
        &json!({ "arn": "arn:aws:codewhisperer:us-east-1:123:profile/ide" }),
    );
    let url = "https://q.us-east-1.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn=arn%3Aaws%3Acodewhisperer%3Aus-east-1%3A123%3Aprofile%2Fcli&resourceType=AGENTIC_REQUEST&isEmailRequired=true";
    fixture
        .http
        .answer(url, json!({ "estimatedUsage": { "total": 10, "used": 2 } }));
    assert_eq!(
        fixture.read(Provider::Kiro).await.windows[0].remaining_percent,
        Some(80)
    );
}

#[tokio::test]
async fn antigravity_refreshes_in_memory_without_changing_cli_credentials() {
    let mut fixture = Fixture::new();
    let path = "/fixture/.gemini/antigravity-cli/antigravity-oauth-token";
    fixture.files.add(path, &json!({
        "token": { "access_token": "expired", "refresh_token": "private", "expiry": "2023-01-01T00:00:00Z" }
    }));
    let original = fixture.files.read(Path::new(path)).unwrap().unwrap();
    fixture.http.answer(
        "https://oauth2.googleapis.com/token",
        json!({ "access_token": "renewed" }),
    );
    let root = "https://daily-cloudcode-pa.googleapis.com/";
    fixture.http.answer(
        &format!("{root}v1internal:loadCodeAssist"),
        json!({ "cloudaicompanionProject": "project" }),
    );
    fixture
        .http
        .answer(&format!("{root}v1internal:fetchAvailableModels"), json!({}));
    fixture.http.answer(
        &format!("{root}v1internal:retrieveUserQuotaSummary"),
        json!({}),
    );
    fixture.read(Provider::Antigravity).await;
    assert_eq!(
        fixture.files.read(Path::new(path)).unwrap().unwrap(),
        original
    );
    assert!(
        fixture.http.calls.lock().unwrap()[1]
            .1
            .iter()
            .any(|(name, value)| *name == "authorization" && value == "Bearer renewed")
    );
}

#[tokio::test]
async fn kiro_sso_uses_the_active_ide_profile_scope() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.aws/sso/cache/kiro-auth-token.json",
        &json!({
            "accessToken": "private",
            "profileArn": "arn:aws:codewhisperer:us-east-1:123:profile/old"
        }),
    );
    fixture.files.add(
        "/fixture/.config/Kiro/User/globalStorage/kiro.kiroagent/profile.json",
        &json!({ "arn": "arn:aws:codewhisperer:eu-central-1:123:profile/current" }),
    );
    let url = "https://q.eu-central-1.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn=arn%3Aaws%3Acodewhisperer%3Aeu-central-1%3A123%3Aprofile%2Fcurrent&resourceType=AGENTIC_REQUEST&isEmailRequired=true";
    fixture
        .http
        .answer(url, json!({ "estimatedUsage": { "total": 10, "used": 3 } }));
    assert_eq!(
        fixture.read(Provider::Kiro).await.windows[0].remaining_percent,
        Some(70)
    );
}

#[tokio::test]
async fn opencode_reads_the_console_sign_in_from_the_opencode_database() {
    let mut fixture = Fixture::new();
    let credential = |access: &str, expires: i64| {
        json!({
            "type": "oauth", "access": access, "refresh": "rt", "expires": expires,
            "metadata": { "accountID": "user_1", "orgID": "org_1",
                          "email": "someone@example.invalid", "orgName": "Personal" }
        })
    };
    fixture.files.opencode = vec![credential("st_session", 1_800_000_000_000)];
    fixture.http.answer(
        "https://opencode.ai/zen/go/v1/usage",
        json!({ "usage": { "weekly": { "percent": 25 } } }),
    );
    {
        let reader = local_reader(Provider::OpencodeGo).unwrap();
        let context = fixture.context();
        let sessions = reader.scan(&context).unwrap();
        let session = sessions.into_iter().next().unwrap().unwrap();
        assert_eq!(session.label, "someone@example.invalid · Personal");
        let usage = session.usage.await.unwrap();
        assert_eq!(usage.windows[0].remaining_percent, Some(75));
    }
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .contains(&("authorization", "Bearer st_session".to_owned()))
    );
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .contains(&("x-opencode-org-id", "org_1".to_owned()))
    );

    fixture.files.opencode = vec![credential("st_session", 1_600_000_000_000)];
    let error = local_reader(Provider::OpencodeGo)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::Expired);
}

#[test]
fn opencode_database_credentials_are_read_without_other_integrations() {
    let file = TempFile::new();
    let db = rusqlite::Connection::open(&file.0).unwrap();
    db.execute_batch(
        "CREATE TABLE credential (id TEXT, integration_id TEXT, value TEXT, active INTEGER,
                                  time_updated INTEGER);
         INSERT INTO credential VALUES
          ('a','claude-agent','{\"type\":\"external\"}',1,2),
          ('b','opencode','{\"type\":\"oauth\",\"access\":\"old\"}',0,3),
          ('c','opencode','{\"type\":\"oauth\",\"access\":\"current\"}',1,1);",
    )
    .unwrap();
    drop(db);
    let credentials = OsFiles.read_opencode_credentials(&file.0).unwrap();
    assert_eq!(
        credentials,
        [
            json!({ "type": "oauth", "access": "current" }),
            json!({ "type": "oauth", "access": "old" })
        ]
    );
}

#[tokio::test]
async fn opencode_keeps_reset_when_the_rolling_window_has_started() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.local/share/opencode-console/credential.json",
        &json!({ "access": "private" }),
    );
    fixture.http.answer(
        "https://opencode.ai/zen/go/v1/usage",
        json!({ "usage": { "rolling": {
            "percent": 0.4, "resetsAt": 1_700_017_970_i64
        } } }),
    );
    let usage = fixture.read(Provider::OpencodeGo).await;
    assert_eq!(usage.windows[0].remaining_percent, Some(100));
    assert_eq!(usage.windows[0].resets_at, Some(1_700_017_970));
}

#[tokio::test]
async fn cursor_accepts_whitespace_in_string_percentages() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.config/cursor/auth.json",
        &json!({ "access_token": jwt(&json!({ "sub": "issuer|user_test" })) }),
    );
    fixture.http.answer(
        "https://cursor.com/api/usage-summary",
        json!({ "individual_usage": { "plan": { "total_percent_used": " 40 " } } }),
    );
    fixture
        .http
        .answer("https://api2.cursor.sh/auth/full_stripe_profile", json!({}));
    fixture.http.answer(
        "https://api2.cursor.sh/auth/stripe_profile",
        json!({"membershipType": "free"}),
    );
    let usage = fixture.read(Provider::Cursor).await;
    assert_eq!(usage.windows[0].remaining_percent, Some(60));
    assert_eq!(usage.plan.as_deref(), Some("Free"));
}

#[tokio::test]
async fn cursor_reads_legacy_plan_usage_aliases() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.config/cursor/auth.json",
        &json!({ "access_token": jwt(&json!({ "sub": "user_test" })) }),
    );
    fixture.http.answer(
        "https://cursor.com/api/usage-summary",
        json!({ "plan_usage": { "totalPercentUsed": 37 }, "billingCycleEnd": "1700000100" }),
    );
    for path in ["full_stripe_profile", "stripe_profile"] {
        fixture.http.replies.insert(
            format!("https://api2.cursor.sh/auth/{path}"),
            Reply {
                status: 403,
                body: json!({}),
                challenge: false,
            },
        );
    }
    let usage = fixture.read(Provider::Cursor).await;
    assert_eq!(usage.windows[0].remaining_percent, Some(63));
    assert_eq!(usage.windows[0].resets_at, Some(1_700_000_100));
    assert_eq!(usage.plan, None);
}

#[tokio::test]
async fn kiro_uses_sso_if_cli_credentials_are_invalid() {
    let mut fixture = Fixture::new();
    fixture.files.kiro = Some(b"{bad json".to_vec());
    fixture.files.add(
        "/fixture/.aws/sso/cache/kiro-auth-token.json",
        &json!({
            "accessToken": "sso-token",
            "profileArn": "arn:aws:codewhisperer:us-east-1:123:profile/sso"
        }),
    );
    let url = "https://q.us-east-1.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn=arn%3Aaws%3Acodewhisperer%3Aus-east-1%3A123%3Aprofile%2Fsso&resourceType=AGENTIC_REQUEST&isEmailRequired=true";
    fixture
        .http
        .answer(url, json!({ "estimatedUsage": { "total": 10, "used": 3 } }));
    assert_eq!(
        fixture.read(Provider::Kiro).await.windows[0].remaining_percent,
        Some(70)
    );
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .iter()
            .any(|(name, value)| *name == "authorization" && value == "Bearer sso-token")
    );
    fixture.files.items.clear();
    let error = local_reader(Provider::Kiro)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
}

struct TempFile(PathBuf);

impl TempFile {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "interquota-contract-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        Self(path)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).unwrap();
    }
}

#[test]
fn os_files_reads_kiro_database_without_writing_it() {
    let file = TempFile::new();
    let db = rusqlite::Connection::open(&file.0).unwrap();
    db.execute_batch("CREATE TABLE auth_kv (key TEXT, value TEXT);")
        .unwrap();
    db.execute(
        "INSERT INTO auth_kv VALUES (?1, ?2)",
        rusqlite::params!["kirocli:social:token", r#"{"access_token":"private"}"#],
    )
    .unwrap();
    drop(db);
    let original = std::fs::read(&file.0).unwrap();
    assert_eq!(
        OsFiles.read_kiro_token(&file.0).unwrap().as_deref(),
        Some(br#"{"access_token":"private"}"#.as_slice())
    );
    assert_eq!(std::fs::read(&file.0).unwrap(), original);
}

#[test]
fn os_files_rejects_oversized_credentials() {
    let file = TempFile::new();
    std::fs::write(&file.0, vec![b'x'; 1024 * 1024 + 1]).unwrap();
    assert_eq!(
        OsFiles.read(&file.0).unwrap_err().status,
        AccountStatus::InvalidData
    );
}

#[test]
fn os_files_reads_and_lists_without_creating_missing_paths() {
    let file = TempFile::new();
    let missing = file.0.with_extension("missing");
    std::fs::write(&file.0, b"credentials").unwrap();
    assert_eq!(
        OsFiles.read(&file.0).unwrap().as_deref(),
        Some(b"credentials".as_slice())
    );
    assert_eq!(OsFiles.read(&missing).unwrap(), None);
    assert_eq!(OsFiles.list(&missing).unwrap(), Vec::<PathBuf>::new());
    assert!(
        OsFiles
            .list(file.0.parent().unwrap())
            .unwrap()
            .contains(&file.0)
    );
    assert_eq!(
        OsFiles.list(&file.0).unwrap_err().status,
        AccountStatus::Unavailable
    );
    assert_eq!(OsFiles.read_kiro_token(&missing).unwrap(), None);
    assert_eq!(
        OsFiles.read_kiro_token(&file.0).unwrap_err().status,
        AccountStatus::InvalidData
    );
}

#[test]
fn os_files_returns_none_for_an_empty_kiro_database() {
    let file = TempFile::new();
    let db = rusqlite::Connection::open(&file.0).unwrap();
    db.execute_batch("CREATE TABLE auth_kv (key TEXT, value TEXT);")
        .unwrap();
    drop(db);
    assert_eq!(OsFiles.read_kiro_token(&file.0).unwrap(), None);
}

#[cfg(unix)]
#[test]
fn os_files_reports_unreadable_paths() {
    let file = TempFile::new();
    assert_eq!(
        OsFiles.read(file.0.parent().unwrap()).unwrap_err().status,
        AccountStatus::Unavailable
    );
    assert_eq!(
        OsFiles
            .read_kiro_token(file.0.parent().unwrap())
            .unwrap_err()
            .status,
        AccountStatus::Unavailable
    );
    std::fs::remove_file(&file.0).unwrap();
    std::os::unix::fs::symlink(&file.0, &file.0).unwrap();
    assert_eq!(
        OsFiles.read(&file.0).unwrap_err().status,
        AccountStatus::Unavailable
    );
    assert_eq!(
        OsFiles.read_kiro_token(&file.0).unwrap_err().status,
        AccountStatus::Unavailable
    );
}

#[test]
fn os_secrets_rejects_invalid_account_ids_before_accessing_the_store() {
    for account in [String::new(), "x".repeat(201)] {
        assert_eq!(
            OsSecrets
                .put(Provider::Codex, &account, "secret")
                .unwrap_err()
                .status,
            AccountStatus::InvalidData
        );
        assert_eq!(
            OsSecrets.get(Provider::Codex, &account).unwrap_err().status,
            AccountStatus::InvalidData
        );
        assert_eq!(
            OsSecrets
                .delete(Provider::Codex, &account)
                .unwrap_err()
                .status,
            AccountStatus::InvalidData
        );
    }
}

#[test]
fn system_clock_and_locations_match_the_environment() {
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let actual = SystemClock.unix_seconds();
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!((i64::try_from(before).unwrap()..=i64::try_from(after).unwrap()).contains(&actual));
    if let Some(locations) = system_locations() {
        assert!(!locations.home.as_os_str().is_empty());
        for (name, path) in [
            ("CODEX_HOME", locations.codex),
            ("GROK_HOME", locations.grok),
            ("KIMI_CODE_HOME", locations.kimi),
            ("VIBE_HOME", locations.vibe),
        ] {
            if let Some(expected) = std::env::var_os(name).filter(|value| !value.is_empty()) {
                assert_eq!(path, PathBuf::from(expected));
            }
        }
    }
}

#[test]
fn system_locations_honors_provider_overrides() {
    if std::env::var_os("INTERQUOTA_TEST_LOCATION_CHILD").is_some() {
        let locations = system_locations().unwrap();
        assert_eq!(locations.codex, PathBuf::from("/test/codex"));
        assert_eq!(locations.grok, PathBuf::from("/test/grok"));
        assert_eq!(locations.kimi, PathBuf::from("/test/kimi"));
        assert_eq!(locations.vibe, PathBuf::from("/test/vibe"));
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            assert_eq!(locations.config, PathBuf::from("/test/config"));
            assert_eq!(locations.data, PathBuf::from("/test/data"));
        }
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "system_locations_honors_provider_overrides"])
        .env("INTERQUOTA_TEST_LOCATION_CHILD", "1")
        .env("CODEX_HOME", "/test/codex")
        .env("GROK_HOME", "/test/grok")
        .env("KIMI_CODE_HOME", "/test/kimi")
        .env("VIBE_HOME", "/test/vibe")
        .env("XDG_CONFIG_HOME", "/test/config")
        .env("XDG_DATA_HOME", "/test/data")
        .output()
        .unwrap();
    assert!(output.status.success(), "child test failed: {output:?}");
}

#[test]
fn provider_capabilities_and_persisted_slugs_are_consistent() {
    for (provider, slug, local, connect) in [
        (Provider::GithubCopilot, "github-copilot", false, true),
        (Provider::Codex, "codex", true, true),
        (Provider::Antigravity, "antigravity", true, true),
        (Provider::Claude, "claude", true, true),
        (Provider::Kiro, "kiro", true, true),
        (Provider::Cursor, "cursor", true, true),
        (Provider::Grok, "grok", true, true),
        (Provider::OpencodeGo, "opencode-go", true, true),
        (Provider::Kimi, "kimi", true, false),
        (Provider::Mistral, "mistral", true, false),
    ] {
        assert_eq!(provider.slug(), slug);
        assert_eq!(provider.can_read_local(), local);
        assert_eq!(provider.can_connect(), connect);
        assert_eq!(local_reader(provider).is_some(), local);
    }
}

fn http_server(response: Vec<u8>) -> (String, JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let count = stream.read(&mut buffer).unwrap();
            assert_ne!(count, 0, "client closed before sending the request");
            request.extend_from_slice(&buffer[..count]);
            if let Some(end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&request[..end]);
                let length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    break;
                }
            }
        }
        stream.write_all(&response).unwrap();
        request
    });
    (format!("http://{address}/usage"), handle)
}

const fn http_request(url: String, method: Method) -> HttpRequest {
    HttpRequest {
        method,
        url,
        headers: Vec::new(),
        json: None,
        form: None,
    }
}

#[tokio::test]
async fn reqwest_adapter_sends_get_json_and_form_requests() {
    let client = ReqwestHttp::new().unwrap();
    let response =
        b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
    for kind in 0..3 {
        let (url, server) = http_server(response.to_vec());
        let mut request = http_request(url, if kind == 0 { Method::Get } else { Method::Post });
        request
            .headers
            .push(("authorization", "Bearer test-token".to_owned()));
        if kind == 1 {
            request.json = Some(json!({ "message": "hello" }));
        } else if kind == 2 {
            request.form = Some(vec![("message", "hello world".to_owned())]);
        }
        let reply = client.send(request).await.unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(reply.json, json!({ "ok": true }));
        assert!(!reply.challenge);
        let captured = String::from_utf8(server.join().unwrap()).unwrap();
        assert!(captured.contains("authorization: Bearer test-token\r\n"));
        match kind {
            0 => assert!(captured.starts_with("GET /usage HTTP/1.1\r\n")),
            1 => {
                assert!(captured.starts_with("POST /usage HTTP/1.1\r\n"));
                assert!(captured.ends_with(r#"{"message":"hello"}"#));
                assert!(captured.contains("content-type: application/json\r\n"));
            }
            _ => {
                assert!(captured.ends_with("message=hello+world"));
                assert!(captured.contains("content-type: application/x-www-form-urlencoded\r\n"));
            }
        }
    }
}

#[tokio::test]
async fn reqwest_adapter_preserves_error_status_and_never_follows_redirects() {
    let client = ReqwestHttp::new().unwrap();
    for (response, status, challenge) in [
        (
            "HTTP/1.1 403 Forbidden\r\ncf-mitigated: challenge\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot json!",
            403,
            true,
        ),
        (
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            302,
            false,
        ),
    ] {
        let (url, server) = http_server(response.as_bytes().to_vec());
        let reply = client.send(http_request(url, Method::Get)).await.unwrap();
        assert_eq!(reply.status, status);
        assert_eq!(reply.json, Value::Null);
        assert_eq!(reply.challenge, challenge);
        server.join().unwrap();
    }
}

#[tokio::test]
async fn reqwest_adapter_rejects_invalid_truncated_and_oversized_responses() {
    let client = ReqwestHttp::new().unwrap();
    let mut chunked =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n100001\r\n"
            .to_vec();
    chunked.extend(vec![b'x'; 1024 * 1024 + 1]);
    chunked.extend_from_slice(b"\r\n0\r\n\r\n");
    for (response, expected) in [
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbad".to_vec(),
            AccountStatus::InvalidData,
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n{}".to_vec(),
            AccountStatus::Unavailable,
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 1048577\r\nConnection: close\r\n\r\n".to_vec(),
            AccountStatus::InvalidData,
        ),
        (chunked, AccountStatus::InvalidData),
    ] {
        let (url, server) = http_server(response);
        let Err(error) = client.send(http_request(url, Method::Get)).await else {
            panic!("invalid response was accepted");
        };
        assert_eq!(error.status, expected);
        server.join().unwrap();
    }
    let Err(error) = client
        .send(http_request("not a URL".to_owned(), Method::Get))
        .await
    else {
        panic!("invalid URL was accepted");
    };
    assert_eq!(error.status, AccountStatus::Unavailable);
}

#[test]
fn remaining_percentages_clamp_and_reject_non_finite_inputs() {
    for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(remaining_from_used(invalid), None);
        assert_eq!(remaining_from_ratio(invalid), None);
    }
    assert_eq!(remaining_from_used(-10.0), Some(100));
    assert_eq!(remaining_from_used(120.0), Some(0));
    assert_eq!(remaining_from_ratio(-0.2), Some(100));
    assert_eq!(remaining_from_ratio(1.2), Some(0));
    assert_eq!(remaining_from_used(12.5), Some(87));
    assert_eq!(remaining_from_ratio(0.125), Some(88));
    assert_eq!(remaining_from_ratio(f64::MAX), Some(0));
    assert_eq!(remaining_from_ratio(-f64::MAX), Some(100));
}

#[tokio::test]
async fn claude_preserves_two_windows_and_reset_times() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.claude/.credentials.json",
        &json!({
            "claudeAiOauth": { "accessToken": "private", "subscriptionType": "pro" }
        }),
    );
    fixture.http.answer(
        "https://api.anthropic.com/api/oauth/usage",
        json!({
            "five_hour": { "utilization": 20.0, "resets_at": "2023-11-15T00:00:00Z" },
            "seven_day": { "utilization": 75.0 }
        }),
    );
    let result = fixture.read(Provider::Claude).await;
    assert_eq!(result.windows[0].remaining_percent, Some(80));
    assert!(result.windows[0].resets_at.is_some());
    assert_eq!(result.windows[1].remaining_percent, Some(25));
    assert_eq!(result.label.as_deref(), Some("pro"));
}

#[tokio::test]
async fn provider_http_failures_remain_distinct_from_empty_usage() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.claude/.credentials.json",
        &json!({ "claudeAiOauth": { "accessToken": "private" } }),
    );
    let url = "https://api.anthropic.com/api/oauth/usage";
    for (status, challenge, expected) in [
        (401, false, AccountStatus::Unauthorized),
        (403, false, AccountStatus::Unauthorized),
        (403, true, AccountStatus::Unavailable),
        (503, false, AccountStatus::Unavailable),
    ] {
        fixture.http.replies.insert(
            url.to_owned(),
            Reply {
                status,
                challenge,
                body: Value::Null,
            },
        );
        let error = local_reader(Provider::Claude)
            .unwrap()
            .read(&fixture.context())
            .await
            .unwrap_err();
        assert_eq!(error.status, expected);
    }
}

#[tokio::test]
async fn local_readers_report_their_registered_provider() {
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let fixture = Fixture::new();
    assert!(
        service
            .refresh_local(Provider::GithubCopilot, &fixture.context())
            .await
            .is_err()
    );
    for provider in Provider::ALL {
        if let Some(reader) = local_reader(provider) {
            assert_eq!(reader.provider(), provider);
        }
    }
}

#[tokio::test]
async fn claude_rejects_invalid_and_expired_credentials() {
    let mut fixture = Fixture::new();
    let path = PathBuf::from("/fixture/.claude/.credentials.json");
    for (bytes, expected) in [
        (b"{".to_vec(), AccountStatus::InvalidData),
        (b"{}".to_vec(), AccountStatus::InvalidData),
        (
            br#"{"claudeAiOauth":{"accessToken":" "}}"#.to_vec(),
            AccountStatus::InvalidData,
        ),
        (
            br#"{"claudeAiOauth":{"accessToken":"test","expiresAt":1600000000}}"#.to_vec(),
            AccountStatus::Expired,
        ),
    ] {
        fixture.files.items.insert(path.clone(), bytes);
        let error = local_reader(Provider::Claude)
            .unwrap()
            .read(&fixture.context())
            .await
            .unwrap_err();
        assert_eq!(error.status, expected);
    }
}

#[tokio::test]
async fn codex_and_cursor_reject_incompatible_login_shapes() {
    let mut fixture = Fixture::new();
    let codex = PathBuf::from("/fixture/.codex/auth.json");
    fixture.files.items.insert(codex.clone(), b"{".to_vec());
    let error = local_reader(Provider::Codex)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
    fixture
        .files
        .add(&codex, &json!({ "OPENAI_API_KEY": "test" }));
    let error = local_reader(Provider::Codex)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::Missing);

    let cursor = "/fixture/.config/cursor/auth.json";
    for token in [
        "not-a-jwt".to_owned(),
        jwt(&json!({ "sub": "issuer|not-a-user" })),
    ] {
        fixture.files.add(cursor, &json!({ "access_token": token }));
        let error = local_reader(Provider::Cursor)
            .unwrap()
            .read(&fixture.context())
            .await
            .unwrap_err();
        assert_eq!(error.status, AccountStatus::InvalidData);
    }
}

#[tokio::test]
async fn codex_preserves_weekly_window_and_ignores_negative_reset_delay() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.codex/auth.json",
        &json!({ "tokens": { "access_token": "test" } }),
    );
    fixture.http.answer(
        "https://chatgpt.com/backend-api/wham/usage",
        json!({
            "rate_limit": { "primary_window": {
                "limit_window_seconds": 604_800, "reset_after_seconds": -1
            } }
        }),
    );
    let usage = fixture.read(Provider::Codex).await;
    assert_eq!(usage.windows[0].label, "Wk");
    assert_eq!(usage.windows[0].resets_at, None);
}

#[tokio::test]
async fn opencode_classifies_subscription_errors_and_empty_usage() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.local/share/opencode-console/credential.json",
        &json!({ "access": "test" }),
    );
    let url = "https://opencode.ai/zen/go/v1/usage";
    for (status, challenge, expected) in [
        (401, false, AccountStatus::Unauthorized),
        (403, false, AccountStatus::Unauthorized),
        (403, true, AccountStatus::Unavailable),
        (503, false, AccountStatus::Unavailable),
    ] {
        fixture.http.replies.insert(
            url.to_owned(),
            Reply {
                status,
                challenge,
                body: Value::Null,
            },
        );
        let error = local_reader(Provider::OpencodeGo)
            .unwrap()
            .read(&fixture.context())
            .await
            .unwrap_err();
        assert_eq!(error.status, expected);
    }
    fixture.http.replies.insert(
        url.to_owned(),
        Reply {
            status: 403,
            challenge: false,
            body: json!({"type": "error", "error": {"type": "EntitlementError"}}),
        },
    );
    let usage = fixture.read(Provider::OpencodeGo).await;
    assert_eq!(usage.windows, Vec::<UsageWindow>::new());
    assert_eq!(usage.plan.as_deref(), Some("Free"));
    assert_eq!(
        usage.note.as_deref(),
        Some("OpenCode reports no quota for Free")
    );
    fixture.http.answer(url, json!({}));
    let usage = fixture.read(Provider::OpencodeGo).await;
    assert_eq!(usage.windows, Vec::<UsageWindow>::new());
    assert_eq!(usage.plan.as_deref(), Some("Go"));
    assert_eq!(usage.note.as_deref(), Some("No usage windows reported"));
}

#[tokio::test]
async fn grok_rejects_unusable_logins_and_uses_highest_product_usage() {
    let mut fixture = Fixture::new();
    let path = "/fixture/.grok/auth.json";
    for (auth, expected) in [
        (json!([]), AccountStatus::InvalidData),
        (json!({ "account": {} }), AccountStatus::Missing),
        (
            json!({ "account": { "key": "test", "expires_at": 1_600_000_000 } }),
            AccountStatus::Expired,
        ),
    ] {
        fixture.files.add(path, &auth);
        let error = local_reader(Provider::Grok)
            .unwrap()
            .read(&fixture.context())
            .await
            .unwrap_err();
        assert_eq!(error.status, expected);
    }
    fixture
        .files
        .add(path, &json!({ "account": { "key": "test" } }));
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({ "config": { "subscriptionTier": "SUBSCRIPTION_TIER_SUPER_X",
            "productUsage": [{ "usagePercent": 12 }, { "usagePercent": 65 }] } }),
    );
    let usage = fixture.read(Provider::Grok).await;
    assert_eq!(usage.label.as_deref(), Some("Super X"));
    assert_eq!(usage.windows[0].remaining_percent, Some(35));
}

#[tokio::test]
async fn grok_preserves_unusual_subscription_tier_names() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.grok/auth.json",
        &json!({ "account": { "key": "test" } }),
    );
    let url = "https://cli-chat-proxy.grok.com/v1/billing";
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing?format=credits",
        json!({"config": {}}),
    );
    for (tier, expected) in [
        ("SUBSCRIPTION_TIER_", "SUBSCRIPTION_TIER_"),
        ("SUBSCRIPTION_TIER_équipe", "équipe"),
    ] {
        fixture
            .http
            .answer(url, json!({ "config": { "subscriptionTier": tier } }));
        assert_eq!(
            fixture.read(Provider::Grok).await.label.as_deref(),
            Some(expected)
        );
    }
}

#[tokio::test]
async fn antigravity_rejects_unusable_logins_and_missing_projects() {
    let mut fixture = Fixture::new();
    let cli = PathBuf::from("/fixture/.gemini/antigravity-cli/antigravity-oauth-token");
    let shared = PathBuf::from("/fixture/.gemini/oauth_creds.json");
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::Missing);
    for bytes in [b"go-keyring-base64:%%%".to_vec(), b"{}".to_vec()] {
        fixture.files.items.insert(cli.clone(), bytes);
        let error = local_reader(Provider::Antigravity)
            .unwrap()
            .read(&fixture.context())
            .await
            .unwrap_err();
        assert_eq!(error.status, AccountStatus::InvalidData);
    }
    fixture.files.items.remove(&cli);
    fixture
        .files
        .add(&shared, &json!({ "access_token": "test" }));
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
    fixture.files.items.remove(&shared);
    fixture.files.add(
        &cli,
        &json!({
            "access_token": "test",
            "id_token": jwt(&json!({ "aud": "another-client" }))
        }),
    );
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
    fixture.files.add(
        &cli,
        &json!({
            "access_token": "test", "expiry_date": 1_600_000_000_i64
        }),
    );
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::Expired);
    fixture.files.add(&cli, &json!({ "access_token": "test" }));
    fixture.http.answer(
        "https://daily-cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
        json!({}),
    );
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
}

#[tokio::test]
async fn antigravity_preserves_credential_failure_precedence() {
    let mut fixture = Fixture::new();
    fixture.external.error = Some(ReadError::new(AccountStatus::Unavailable, "keyring failed"));
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.message, "keyring failed");
    fixture.files.items.insert(
        PathBuf::from("/fixture/.gemini/antigravity-cli/antigravity-oauth-token"),
        b"invalid json".to_vec(),
    );
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.message, "Antigravity login has invalid JSON");
    fixture.files.items.remove(Path::new(
        "/fixture/.gemini/antigravity-cli/antigravity-oauth-token",
    ));
    fixture.files.items.insert(
        PathBuf::from("/fixture/.gemini/oauth_creds.json"),
        b"invalid json".to_vec(),
    );
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.message, "Antigravity login has invalid JSON");
}

#[tokio::test]
async fn antigravity_uses_bucket_ids_and_disabled_state_when_group_is_unknown() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.gemini/antigravity-cli/antigravity-oauth-token",
        &json!({ "access_token": "test" }),
    );
    let root = "https://daily-cloudcode-pa.googleapis.com/";
    fixture.http.answer(
        &format!("{root}v1internal:loadCodeAssist"),
        json!({ "cloudaicompanionProject": { "id": "p" } }),
    );
    fixture
        .http
        .answer(&format!("{root}v1internal:fetchAvailableModels"), json!({}));
    fixture.http.answer(
        &format!("{root}v1internal:retrieveUserQuotaSummary"),
        json!({
            "groups": [{ "buckets": [
                { "bucketId": "gemini-weekly", "disabled": true },
                { "bucketId": "3p-5h", "remainingFraction": 0.6, "resetTime": "1700000100000" },
                { "bucketId": "argon-weekly", "remainingFraction": 0.2 },
                { "bucketId": "unknown-weekly", "remainingFraction": 0.5 },
                { "bucketId": "gemini-unknown", "remainingFraction": 0.5 }
            ] }]
        }),
    );
    let usage = fixture.read(Provider::Antigravity).await;
    assert_eq!(usage.windows[1].remaining_percent, Some(0));
    assert_eq!(usage.windows[2].remaining_percent, Some(60));
    assert_eq!(usage.windows[2].resets_at, Some(1_700_000_100));
    assert_eq!(usage.windows[4].label, "Argon Wk");
    assert_eq!(usage.windows[4].remaining_percent, Some(20));
}

#[tokio::test]
async fn antigravity_classifies_claude_group_by_display_name() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.gemini/antigravity-cli/antigravity-oauth-token",
        &json!({ "access_token": "test" }),
    );
    let root = "https://daily-cloudcode-pa.googleapis.com/";
    fixture.http.answer(
        &format!("{root}v1internal:loadCodeAssist"),
        json!({ "cloudaicompanionProject": "p" }),
    );
    fixture
        .http
        .answer(&format!("{root}v1internal:fetchAvailableModels"), json!({}));
    fixture.http.answer(
        &format!("{root}v1internal:retrieveUserQuotaSummary"),
        json!({
            "groups": [{ "displayName": "unused" }, { "displayName": "GPT", "buckets": [
                { "bucketId": "other", "window": "weekly", "remainingFraction": 0.4 }
            ] }]
        }),
    );
    let usage = fixture.read(Provider::Antigravity).await;
    assert_eq!(usage.windows[3].label, "Claude/GPT Wk");
    assert_eq!(usage.windows[3].remaining_percent, Some(40));
}

#[tokio::test]
async fn kiro_rejects_expired_credentials_and_reads_top_level_bonus() {
    let mut fixture = Fixture::new();
    fixture.files.kiro = Some(serde_json::to_vec(&json!({
        "access_token": "test", "profile_arn": "arn:aws:x:us-east-1:a:p", "expires_at": 1_600_000_000
    })).unwrap());
    let error = local_reader(Provider::Kiro)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::Expired);
    fixture.files.kiro = Some(
        serde_json::to_vec(&json!({
            "access_token": "test", "profile_arn": "arn:aws:x:us-east-1:a:p"
        }))
        .unwrap(),
    );
    let url = "https://q.us-east-1.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn=arn%3Aaws%3Ax%3Aus-east-1%3Aa%3Ap&resourceType=AGENTIC_REQUEST&isEmailRequired=true";
    fixture.http.answer(
        url,
        json!({ "estimatedUsage": { "total": 0 }, "bonus": { "total": 20, "used": 5 } }),
    );
    let usage = fixture.read(Provider::Kiro).await;
    assert_eq!(usage.windows[0].remaining_percent, None);
    assert_eq!(usage.windows[1].remaining_percent, Some(75));
}

#[tokio::test]
async fn kiro_uses_nested_trial_credits_and_rejects_missing_profile() {
    let mut fixture = Fixture::new();
    fixture.files.kiro = Some(br#"{"access_token":"test"}"#.to_vec());
    let error = local_reader(Provider::Kiro)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
    fixture.files.kiro = Some(
        serde_json::to_vec(&json!({
            "access_token": "test", "profile_arn": "arn:aws:x:us-east-1:a:p"
        }))
        .unwrap(),
    );
    let url = "https://q.us-east-1.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn=arn%3Aaws%3Ax%3Aus-east-1%3Aa%3Ap&resourceType=AGENTIC_REQUEST&isEmailRequired=true";
    fixture.http.answer(
        url,
        json!({ "usageBreakdowns": [{
        "limit": 10, "used": 4,
        "freeTrialInfo": { "usageLimitWithPrecision": 8, "currentUsageWithPrecision": 2 }
    }] }),
    );
    let usage = fixture.read(Provider::Kiro).await;
    assert_eq!(usage.windows[0].remaining_percent, Some(60));
    assert_eq!(usage.windows[1].remaining_percent, Some(75));
}

#[cfg(not(target_os = "macos"))]
#[tokio::test]
async fn missing_claude_file_is_not_reported_as_a_keyring_failure() {
    let fixture = Fixture::new();
    let error = local_reader(Provider::Claude)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::Missing);
}

#[cfg(not(any(target_os = "macos", windows)))]
fn claude_desktop(fixture: &mut Fixture) {
    fixture.files.add(
        "/fixture/.config/Claude/config.json",
        &json!({ "lastActiveOrgUuid": "org-1", "lastKnownAccountUuid": "user-1" }),
    );
    fixture.files.cookies.insert(
        PathBuf::from("/fixture/.config/Claude/Cookies"),
        ChromiumCookie {
            host: ".claude.ai".to_owned(),
            value: "desktop-session".to_owned(),
            ..ChromiumCookie::default()
        },
    );
}

#[cfg(not(any(target_os = "macos", windows)))]
#[tokio::test]
async fn claude_desktop_sign_in_is_imported_without_claude_code() {
    let mut fixture = Fixture::new();
    claude_desktop(&mut fixture);
    let url = "https://claude.ai/api/organizations/org-1/usage";
    fixture
        .http
        .answer(url, json!({ "five_hour": null, "seven_day": null }));
    fixture.http.answer(
        "https://claude.ai/api/organizations/org-1",
        json!({ "capabilities": ["chat"] }),
    );
    let usage = fixture.read(Provider::Claude).await;
    assert_eq!(usage.windows, []);
    assert_eq!(usage.plan.as_deref(), Some("Free"));
    assert_eq!(usage.note.as_deref(), Some("No usage limits on this plan"));
    let calls = fixture.http.calls.lock().unwrap().clone();
    assert_eq!(calls[0].0, url);
    assert!(
        calls[0]
            .1
            .contains(&("cookie", "sessionKey=desktop-session".to_owned()))
    );
}

#[cfg(not(any(target_os = "macos", windows)))]
#[tokio::test]
async fn claude_code_login_precedes_the_same_desktop_account() {
    let mut fixture = Fixture::new();
    claude_desktop(&mut fixture);
    fixture.files.add(
        "/fixture/.claude/.credentials.json",
        &json!({ "claudeAiOauth": { "accessToken": "private" } }),
    );
    fixture.files.add(
        "/fixture/.claude.json",
        &json!({ "oauthAccount": { "accountUuid": "user-1", "organizationUuid": "org-1" } }),
    );
    fixture.http.answer(
        "https://claude.ai/api/organizations/org-1/usage",
        json!({ "five_hour": { "utilization": 40 }, "seven_day": null }),
    );
    fixture.http.answer(
        "https://claude.ai/api/organizations/org-1",
        json!({ "capabilities": ["chat", "claude_max"], "rate_limit_tier": "default_claude_max_5x" }),
    );
    let reader = local_reader(Provider::Claude).unwrap();
    let context = fixture.context();
    let sessions = reader.scan(&context).unwrap();
    let ids: Vec<_> = sessions
        .iter()
        .map(|session| session.as_ref().unwrap().id.clone())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1], "Desktop and Code share an account id");
    let desktop = sessions.into_iter().nth(1).unwrap().unwrap();
    assert!(desktop.label.starts_with("Claude Desktop"));
    let usage = desktop.usage.await.unwrap();
    assert_eq!(usage.windows[0].remaining_percent, Some(60));
    assert_eq!(usage.windows[1].remaining_percent, None);
    assert_eq!(usage.plan.as_deref(), Some("Max 5x"));
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn claude_uses_keychain_when_file_has_no_oauth_credentials() {
    let mut fixture = Fixture::new();
    fixture
        .files
        .add("/fixture/.claude/.credentials.json", &json!({}));
    fixture.external.items.insert(
        ("Claude Code-credentials".to_owned(), String::new()),
        serde_json::to_vec(&json!({ "claudeAiOauth": { "accessToken": "private" } })).unwrap(),
    );
    fixture
        .http
        .answer("https://api.anthropic.com/api/oauth/usage", json!({}));
    assert_eq!(fixture.read(Provider::Claude).await.windows.len(), 2);
}

#[tokio::test]
async fn codex_uses_account_scope_from_id_token() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.codex/auth.json",
        &json!({
            "tokens": { "access_token": "private", "id_token": jwt(&json!({
                "https://api.openai.com/auth": { "chatgpt_account_id": "org-7" }
            })) }
        }),
    );
    fixture.http.answer(
        "https://chatgpt.com/backend-api/wham/usage",
        json!({
            "rate_limit": { "primary_window": { "used_percent": 12.0, "reset_after_seconds": 60 },
                "secondary_window": { "used_percent": 40.0 } }
        }),
    );
    let result = fixture.read(Provider::Codex).await;
    assert_eq!(result.windows[0].remaining_percent, Some(88));
    assert_eq!(result.windows[0].resets_at, Some(1_700_000_060));
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .iter()
            .any(|(name, value)| *name == "ChatGPT-Account-Id" && value == "org-7")
    );
}

#[tokio::test]
async fn codex_prefers_account_id_and_treats_empty_login_as_invalid() {
    let mut fixture = Fixture::new();
    let path = "/fixture/.codex/auth.json";
    fixture.files.add(path, &json!({
        "tokens": { "access_token": "private", "id_token": jwt(&json!({
            "https://api.openai.com/auth": { "account_id": "workspace", "chatgpt_account_id": "personal" }
        })) }
    }));
    fixture
        .http
        .answer("https://chatgpt.com/backend-api/wham/usage", json!({}));
    fixture.read(Provider::Codex).await;
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .iter()
            .any(|(name, value)| *name == "ChatGPT-Account-Id" && value == "workspace")
    );
    fixture.files.add(path, &json!({ "OPENAI_API_KEY": null }));
    let error = local_reader(Provider::Codex)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
}

#[cfg(not(any(target_os = "macos", windows)))]
#[tokio::test]
async fn cursor_ide_token_encrypted_at_rest_is_decrypted_with_the_keyring_password() {
    use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};

    let mut key = [0; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(b"cursor-password", b"saltysalt", 1, &mut key);
    let access = jwt(&json!({ "sub": "github|user_ide" }));
    let mut sealed = b"v11".to_vec();
    sealed.extend(
        cbc::Encryptor::<aes::Aes128>::new(&key.into(), &[b' '; 16].into())
            .encrypt_padded_vec::<Pkcs7>(access.as_bytes()),
    );
    let mut fixture = Fixture::new();
    fixture.files.cursor = Some(json!({
        "accessToken": format!(
            "cursor-safe-storage:v1:{}",
            base64::engine::general_purpose::STANDARD.encode(sealed)
        ),
    }));
    fixture.http.answer(
        "https://cursor.com/api/usage-summary",
        json!({ "individualUsage": { "plan": { "totalPercentUsed": 81.0 } } }),
    );
    fixture.http.answer(
        "https://api2.cursor.sh/auth/full_stripe_profile",
        json!({"membershipType": "enterprise", "individualMembershipType": "pro"}),
    );
    let read = local_reader(Provider::Cursor)
        .unwrap()
        .read(&fixture.context())
        .await;
    assert_eq!(read.unwrap_err().status, AccountStatus::InvalidData);

    fixture
        .external
        .safe_storage
        .insert("Cursor".to_owned(), b"cursor-password".to_vec());
    let usage = fixture.read(Provider::Cursor).await;
    assert_eq!(usage.windows[0].remaining_percent, Some(19));
    assert_eq!(usage.plan.as_deref(), Some("Enterprise"));
    let cookie = format!("WorkosCursorSessionToken=user_ide%3A%3A{access}");
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .contains(&("cookie", cookie))
    );
}

#[tokio::test]
async fn cursor_sends_a_session_cookie_and_uses_plan_percent() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.config/cursor/auth.json",
        &json!({
            "access_token": jwt(&json!({ "sub": "issuer|user_abc" }))
        }),
    );
    fixture.http.answer(
        "https://cursor.com/api/usage-summary",
        json!({
            "individualUsage": { "plan": {
                "totalPercentUsed": 36.0, "autoPercentUsed": 10.0, "apiPercentUsed": 75.0
            } },
            "spendLimitUsage": { "individualLimit": 2000, "individualRemaining": 500 },
            "billingCycleEnd": "2023-11-20T00:00:00Z"
        }),
    );
    fixture.http.answer(
        "https://api2.cursor.sh/auth/full_stripe_profile",
        json!({"membershipType": "free", "individualMembershipType": "pro_plus"}),
    );
    let usage = fixture.read(Provider::Cursor).await;
    assert_eq!(usage.plan.as_deref(), Some("Pro+"));
    let windows: Vec<_> = usage
        .windows
        .iter()
        .map(|window| (window.label.as_str(), window.remaining_percent))
        .collect();
    assert_eq!(
        windows,
        [
            ("Plan", Some(64)),
            ("Auto", Some(90)),
            ("API", Some(25)),
            ("On-demand", Some(25))
        ]
    );
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .iter()
            .any(|(name, value)| *name == "cookie"
                && value.starts_with("WorkosCursorSessionToken=user_abc%3A%3A"))
    );
}

#[tokio::test]
async fn grok_uses_the_credit_pair_when_percent_is_absent() {
    let mut fixture = Fixture::new();
    fixture.files.add("/fixture/.grok/auth.json", &json!({
        "issuer": { "key": "private", "expires_at": 1_800_000_000, "email": "person@example.invalid" }
    }));
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({
            "config": { "monthlyLimit": { "val": 200.0 }, "used": { "val": 50.0 } }
        }),
    );
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing?format=credits",
        json!({"config": {
            "creditUsagePercent": 50,
            "subscriptionTier": "SUBSCRIPTION_TIER_X_PLUS"
        }}),
    );
    let usage = fixture.read(Provider::Grok).await;
    assert_eq!(usage.windows[0].remaining_percent, Some(75));
    assert_eq!(usage.label.as_deref(), Some("person@example.invalid"));
    assert_eq!(usage.plan.as_deref(), Some("X Plus"));
}

#[tokio::test]
async fn grok_import_saves_the_active_subscription_when_billing_has_no_tier() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.grok/auth.json",
        &json!({"issuer": {"key": "fixture", "email": "person@example.invalid"}}),
    );
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({"config": {"creditUsagePercent": 25}}),
    );
    fixture.http.replies.insert(
        "https://cli-chat-proxy.grok.com/v1/billing?format=credits".to_owned(),
        Reply {
            status: 403,
            body: json!({}),
            challenge: false,
        },
    );
    fixture.http.answer(
        "https://grok.com/rest/subscriptions",
        json!({"subscriptions": [
            {"status": "SUBSCRIPTION_STATUS_INACTIVE", "tier": "SUBSCRIPTION_TIER_X_PLUS"},
            {"status": "SUBSCRIPTION_STATUS_ACTIVE", "tier": "SUBSCRIPTION_TIER_SUPER_X"}
        ]}),
    );
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let imported = service
        .import_local(Provider::Grok, &fixture.context())
        .await
        .unwrap();
    assert_eq!(imported.issues, Vec::<ReadError>::new());
    let store = service.into_repository();
    let account = store.accounts().unwrap().pop().unwrap();
    let saved = store.latest(Provider::Grok, &account.id).unwrap().unwrap();
    assert_eq!(saved.plan.as_deref(), Some("Super X"));
    assert_eq!(saved.windows[0].remaining_percent, Some(75));
    assert_eq!(account.label.as_deref(), Some("person@example.invalid"));
}

#[tokio::test]
async fn grok_uses_the_credits_view_when_legacy_allocation_is_zero() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.grok/auth.json",
        &json!({"issuer": {"key": "fixture", "email": "person@example.invalid"}}),
    );
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({"config": {
            "monthlyLimit": {"val": 0},
            "billingPeriodEnd": "2027-01-01T00:00:00Z"
        }}),
    );
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing?format=credits",
        json!({"config": {
            "creditUsagePercent": 35,
            "subscriptionTier": "SUBSCRIPTION_TIER_X_PLUS",
            "currentPeriod": {"type": "USAGE_PERIOD_TYPE_WEEKLY", "end": "2026-12-20T00:00:00Z"}
        }}),
    );
    let usage = fixture.read(Provider::Grok).await;
    assert_eq!(
        usage.windows,
        [UsageWindow::new("Weekly", Some(65), Some(1_797_724_800))]
    );
    assert_eq!(usage.note, None);
    assert_eq!(usage.label.as_deref(), Some("person@example.invalid"));
    assert_eq!(usage.plan.as_deref(), Some("X Plus"));
}

#[tokio::test]
async fn grok_displays_a_readable_subscription_when_email_is_missing() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.grok/auth.json",
        &json!({ "account": { "key": "private" } }),
    );
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({ "config": { "subscriptionTier": "SUBSCRIPTION_TIER_X_PLUS", "creditUsagePercent": 0 } }),
    );
    assert_eq!(
        fixture.read(Provider::Grok).await.label.as_deref(),
        Some("X Plus")
    );
}

#[tokio::test]
async fn grok_prefers_active_login_without_an_expiry() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.grok/auth.json",
        &json!({
            "first": { "key": "no-expiry", "email": "current@example.invalid" },
            "second": { "key": "dated", "expires_at": 1_800_000_000 }
        }),
    );
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({"config": {"creditUsagePercent": 0, "subscriptionTier": "SUBSCRIPTION_TIER_FREE"}}),
    );
    assert_eq!(
        fixture.read(Provider::Grok).await.label.as_deref(),
        Some("current@example.invalid")
    );
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .iter()
            .any(|(name, value)| *name == "authorization" && value == "Bearer no-expiry")
    );
}

#[tokio::test]
async fn kimi_normalizes_ratios_and_expired_logins() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.kimi-code/credentials/kimi-code.json",
        &json!({
            "access_token": "private", "expires_at": 1_800_000_000.0
        }),
    );
    fixture.http.answer(
        "https://api.kimi.com/coding/v1/usages",
        json!({
            "usages": { "limit_5h": { "used_ratio": "0.25", "reset_time": "2023-11-15T00:00:00Z" } }
        }),
    );
    assert_eq!(
        fixture.read(Provider::Kimi).await.windows[0].remaining_percent,
        Some(75)
    );
    fixture.files.add(
        "/fixture/.kimi-code/credentials/kimi-code.json",
        &json!({
            "access_token": "private", "expires_at": 1_600_000_000.0
        }),
    );
    assert_eq!(
        local_reader(Provider::Kimi)
            .unwrap()
            .read(&fixture.context())
            .await
            .unwrap_err()
            .status,
        AccountStatus::Expired
    );
}

#[tokio::test]
async fn kimi_skips_invalid_windows_and_reports_missing_usage() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.kimi-code/credentials/kimi-code.json",
        &json!({ "access_token": "private", "expires_at": 1_800_000_000 }),
    );
    let url = "https://api.kimi.com/coding/v1/usages";
    fixture.http.answer(
        url,
        json!({ "usages": {
            "limit_5h": { "reset_time": "2027-01-01T00:00:00Z" },
            "limit_7d": { "used_ratio": "NaN" },
            "limit_month_total": { "used_ratio": "0.1" }
        } }),
    );
    let usage = fixture.read(Provider::Kimi).await;
    assert_eq!(usage.windows.len(), 1);
    assert_eq!(usage.windows[0].label, "Mo");
    assert_eq!(usage.windows[0].remaining_percent, Some(90));
    fixture
        .http
        .answer(url, json!({ "usages": { "limit_5h": {} } }));
    let usage = fixture.read(Provider::Kimi).await;
    assert_eq!(usage.windows, Vec::<UsageWindow>::new());
    assert_eq!(usage.note.as_deref(), Some("No usage data"));
}

#[tokio::test]
async fn opencode_go_clears_an_unstarted_rolling_reset() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.local/share/opencode-console/credential.json",
        &json!({"access":"private"}),
    );
    fixture.http.answer(
        "https://opencode.ai/zen/go/v1/usage",
        json!({
            "usage": { "rolling": { "percent": 0.0, "resetsAt": 1_700_018_000_i64 },
                "weekly": { "percent": 22.0 } }
        }),
    );
    let usage = fixture.read(Provider::OpencodeGo).await;
    assert_eq!(usage.windows[0].resets_at, None);
    assert_eq!(usage.windows[1].remaining_percent, Some(78));
}

#[tokio::test]
async fn kiro_uses_cli_token_and_preserves_bonus_pool() {
    let mut fixture = Fixture::new();
    fixture.files.kiro = Some(serde_json::to_vec(&json!({
        "access_token": "private", "profile_arn": "arn:aws:codewhisperer:eu-central-1:123:profile/one"
    })).unwrap());
    let url = "https://q.eu-central-1.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn=arn%3Aaws%3Acodewhisperer%3Aeu-central-1%3A123%3Aprofile%2Fone&resourceType=AGENTIC_REQUEST&isEmailRequired=true";
    fixture.http.answer(
        url,
        json!({
            "estimatedUsage": { "total": 100.0, "used": 20.0 },
            "bonusCredits": { "total": 50.0, "used": 5.0 }
        }),
    );
    let usage = fixture.read(Provider::Kiro).await;
    assert_eq!(
        usage
            .windows
            .iter()
            .map(|item| item.remaining_percent)
            .collect::<Vec<_>>(),
        vec![Some(80), Some(90)]
    );
}

#[tokio::test]
async fn kiro_selects_the_credit_pool_over_other_breakdowns() {
    let mut fixture = Fixture::new();
    fixture.files.kiro = Some(serde_json::to_vec(&json!({
        "access_token": "private", "profile_arn": "arn:aws:codewhisperer:eu-central-1:123:profile/one"
    })).unwrap());
    let url = "https://q.eu-central-1.amazonaws.com/getUsageLimits?origin=AI_EDITOR&profileArn=arn%3Aaws%3Acodewhisperer%3Aeu-central-1%3A123%3Aprofile%2Fone&resourceType=AGENTIC_REQUEST&isEmailRequired=true";
    fixture.http.answer(
        url,
        json!({ "usageBreakdownList": [
        { "type": "OTHER", "usageLimit": 10, "currentUsage": 9 },
        { "type": "CREDIT", "usageLimit": 500, "currentUsage": 190 }
    ] }),
    );
    assert_eq!(
        fixture.read(Provider::Kiro).await.windows[0].remaining_percent,
        Some(62)
    );
}

#[tokio::test]
async fn kiro_rejects_a_malformed_profile_instead_of_using_another_scope() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.aws/sso/cache/kiro-auth-token.json",
        &json!({
            "access_token": "private", "profile_arn": "arn:aws:codewhisperer:us-east-1:123:profile/old"
        }),
    );
    fixture.files.items.insert(
        PathBuf::from("/fixture/.config/Kiro/User/globalStorage/kiro.kiroagent/profile.json"),
        b"{".to_vec(),
    );
    let error = local_reader(Provider::Kiro)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
    assert_eq!(fixture.http.calls.lock().unwrap().len(), 0);
}

#[tokio::test]
async fn codex_uses_reported_window_lengths_and_rounds_used_percent() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.codex/auth.json",
        &json!({ "tokens": { "access_token": "private" } }),
    );
    fixture.http.answer(
        "https://chatgpt.com/backend-api/wham/usage",
        json!({ "rate_limit": {
            "primary_window": { "used_percent": 12.5, "limit_window_seconds": 3600 },
            "secondary_window": { "used_percent": 0, "limit_window_seconds": 86400 }
        } }),
    );
    let usage = fixture.read(Provider::Codex).await;
    assert_eq!(usage.windows[0].label, "1h");
    assert_eq!(usage.windows[0].remaining_percent, Some(87));
    assert_eq!(usage.windows[1].label, "1d");
}

#[tokio::test]
async fn antigravity_runs_the_three_request_protocol() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.gemini/antigravity-cli/antigravity-oauth-token",
        &json!({
            "access_token": "private", "expiry_date": 1_800_000_000_000_i64
        }),
    );
    let root = "https://daily-cloudcode-pa.googleapis.com/";
    fixture.http.answer(
        &format!("{root}v1internal:loadCodeAssist"),
        json!({
            "cloudaicompanionProject": "project-7",
            "currentTier": {"name": "Free"},
            "paidTier": {"name": "Google AI Pro"}
        }),
    );
    fixture
        .http
        .answer(&format!("{root}v1internal:fetchAvailableModels"), json!({}));
    fixture.http.answer(
        &format!("{root}v1internal:retrieveUserQuotaSummary"),
        json!({
            "groups": [{ "displayName": "Gemini", "buckets": [
                { "bucketId": "gemini-5h", "window": "5h", "remainingFraction": 0.62, "resetTime": 0 },
                { "bucketId": "gemini-weekly", "window": "weekly", "remainingFraction": 0.9 }
            ] }]
        }),
    );
    let usage = fixture.read(Provider::Antigravity).await;
    assert_eq!(usage.plan.as_deref(), Some("Google AI Pro"));
    assert_eq!(usage.windows[0].remaining_percent, Some(62));
    assert_eq!(usage.windows[0].resets_at, None);
    assert_eq!(usage.windows[1].remaining_percent, Some(90));
    let calls = fixture.http.calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    let user_agent = |index: usize| {
        calls[index]
            .1
            .iter()
            .find(|(name, _)| *name == "user-agent")
            .unwrap()
            .1
            .as_str()
    };
    assert!(user_agent(0).contains("google-api-nodejs-client/"));
    assert!(user_agent(1).starts_with("antigravity/1."));
    assert!(user_agent(2).starts_with("antigravity/cli/"));
}

#[tokio::test]
async fn antigravity_classifies_groups_and_only_shows_reported_argon_windows() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.gemini/antigravity-cli/antigravity-oauth-token",
        &json!({ "access_token": "private" }),
    );
    let root = "https://daily-cloudcode-pa.googleapis.com/";
    fixture.http.answer(
        &format!("{root}v1internal:loadCodeAssist"),
        json!({ "cloudaicompanionProject": "project" }),
    );
    fixture
        .http
        .answer(&format!("{root}v1internal:fetchAvailableModels"), json!({}));
    fixture.http.answer(
        &format!("{root}v1internal:retrieveUserQuotaSummary"),
        json!({
            "groups": [
                { "displayName": "Gemini", "buckets": [
                    { "bucketId": "3p-5h", "remainingFraction": 0.065 }
                ] },
                { "displayName": "Gemini Argon", "buckets": [
                    { "bucketId": "argon-weekly", "remainingFraction": 0.25 }
                ] }
            ]
        }),
    );
    let windows = fixture.read(Provider::Antigravity).await.windows;
    assert_eq!(windows.len(), 5);
    assert_eq!(windows[0].label, "5h");
    assert_eq!(windows[0].remaining_percent, Some(7));
    assert_eq!(windows[2].remaining_percent, None);
    assert_eq!(windows[4].label, "Argon Wk");
    assert_eq!(windows[4].remaining_percent, Some(25));
}

#[tokio::test]
async fn antigravity_reads_encoded_keyring_without_changing_provider_files() {
    let mut fixture = Fixture::new();
    let path = "/fixture/.gemini/antigravity-cli/antigravity-oauth-token";
    fixture.files.add(
        path,
        &json!({
            "access_token": "old", "expiry_date": 1_600_000_000_000_i64
        }),
    );
    let original = fixture.files.read(Path::new(path)).unwrap().unwrap();
    let keyring = json!({
        "token": { "access_token": "current" },
        "id_token_email": "account@example.invalid"
    });
    let encoded = base64::engine::general_purpose::STANDARD.encode(keyring.to_string());
    fixture.external.items.insert(
        ("gemini".to_owned(), "antigravity".to_owned()),
        format!("go-keyring-base64:{encoded}\n").into_bytes(),
    );
    let root = "https://daily-cloudcode-pa.googleapis.com/";
    fixture.http.answer(
        &format!("{root}v1internal:loadCodeAssist"),
        json!({ "cloudaicompanionProject": { "projectId": "project" } }),
    );
    fixture
        .http
        .answer(&format!("{root}v1internal:fetchAvailableModels"), json!({}));
    fixture.http.answer(
        &format!("{root}v1internal:retrieveUserQuotaSummary"),
        json!({}),
    );
    assert_eq!(
        fixture.read(Provider::Antigravity).await.label.as_deref(),
        Some("account@example.invalid")
    );
    assert_eq!(
        fixture.files.read(Path::new(path)).unwrap().unwrap(),
        original
    );
    assert!(
        fixture.http.calls.lock().unwrap()[0]
            .1
            .iter()
            .any(|(name, value)| *name == "authorization" && value == "Bearer current")
    );
}

#[tokio::test]
async fn antigravity_reports_invalid_credentials_without_disclosing_them() {
    let mut fixture = Fixture::new();
    fixture.files.items.insert(
        PathBuf::from("/fixture/.gemini/antigravity-cli/antigravity-oauth-token"),
        b"private-invalid-json".to_vec(),
    );
    let error = local_reader(Provider::Antigravity)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
    assert!(!format!("{error:?}").contains("private-invalid-json"));
}

#[tokio::test]
async fn service_keeps_failure_distinct_from_the_last_reading() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.claude/.credentials.json",
        &json!({
            "claudeAiOauth": { "accessToken": "private" }
        }),
    );
    fixture.http.answer(
        "https://api.anthropic.com/api/oauth/usage",
        json!({
            "five_hour": { "utilization": 50.0 }
        }),
    );
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let ready = service
        .refresh_local(Provider::Claude, &fixture.context())
        .await
        .unwrap();
    assert_eq!(ready.status, AccountStatus::Ready);
    fixture.files.items.clear();
    let missing = service
        .refresh_local(Provider::Claude, &fixture.context())
        .await
        .unwrap();
    assert_eq!(missing.status, AccountStatus::Missing);
    let store = service.into_repository();
    assert_eq!(
        store
            .latest(Provider::Claude, "local:claude")
            .unwrap()
            .unwrap()
            .windows[0]
            .remaining_percent,
        Some(50)
    );
}

struct FailingRepository {
    fail_save: bool,
}

impl Repository for FailingRepository {
    fn save(
        &mut self,
        _: &interquota_core::Account,
        _: Option<&Reading>,
    ) -> Result<(), StoreError> {
        Err(rusqlite::Error::InvalidQuery.into())
    }

    fn accounts(&self) -> Result<Vec<interquota_core::Account>, StoreError> {
        if self.fail_save {
            Ok(Vec::new())
        } else {
            Err(rusqlite::Error::InvalidQuery.into())
        }
    }

    fn history(&self, _: Provider, _: &str, _: u32) -> Result<Vec<Reading>, StoreError> {
        unreachable!("refresh does not load history")
    }
}

#[tokio::test]
async fn service_propagates_repository_errors() {
    let fixture = Fixture::new();
    for fail_save in [false, true] {
        let mut service = UsageService::new(FailingRepository { fail_save });
        assert!(matches!(
            service
                .refresh_local(Provider::Claude, &fixture.context())
                .await,
            Err(ServiceError::Storage(StoreError::Database(_)))
        ));
    }
}

#[tokio::test]
async fn service_preserves_account_label_when_a_later_reading_has_none() {
    let mut fixture = Fixture::new();
    let path = "/fixture/.claude/.credentials.json";
    let url = "https://api.anthropic.com/api/oauth/usage";
    fixture.files.add(
        path,
        &json!({ "claudeAiOauth": {
        "accessToken": "test", "subscriptionType": "pro"
    } }),
    );
    fixture.http.answer(url, json!({}));
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    service
        .refresh_local(Provider::Claude, &fixture.context())
        .await
        .unwrap();
    fixture
        .files
        .add(path, &json!({ "claudeAiOauth": { "accessToken": "test" } }));
    let account = service
        .refresh_local(Provider::Claude, &fixture.context())
        .await
        .unwrap();
    assert_eq!(account.label.as_deref(), Some("pro"));
    let latest = service
        .into_repository()
        .latest(Provider::Claude, "local:claude")
        .unwrap()
        .unwrap();
    assert_eq!(latest.account_label.as_deref(), Some("pro"));
}

#[tokio::test]
async fn service_saves_the_plan_separately_from_the_account_email() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.codex/auth.json",
        &codex_login("workspace", "fixture"),
    );
    fixture.http.answer(
        "https://chatgpt.com/backend-api/wham/usage",
        json!({ "plan_type": "plus" }),
    );
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    service
        .import_local(Provider::Codex, &fixture.context())
        .await
        .unwrap();
    let store = service.into_repository();
    let accounts = store.accounts().unwrap();
    let [account] = accounts.as_slice() else {
        panic!("expected one imported account");
    };
    let reading = store.latest(Provider::Codex, &account.id).unwrap().unwrap();
    assert_eq!(reading.plan.as_deref(), Some("plus"));
    assert_eq!(reading.account_label, account.label);
    assert!(reading.account_label.unwrap().contains('@'));
}

#[test]
fn sqlite_deduplicates_and_limits_history() {
    let mut store = SqliteStore::memory().unwrap();
    let account = interquota_core::Account {
        provider: Provider::Codex,
        id: "local:codex".to_owned(),
        label: None,
        source: AccountSource::Local,
        status: AccountStatus::Ready,
        updated_at: 1,
        error: None,
    };
    for observed_at in 0..1002 {
        let reading = Reading {
            provider: Provider::Codex,
            account_id: account.id.clone(),
            observed_at,
            account_label: None,
            plan: None,
            windows: vec![UsageWindow::new("5h", Some(80), None)],
            note: None,
        };
        store.save(&account, Some(&reading)).unwrap();
    }
    assert_eq!(store.accounts().unwrap().len(), 1);
    let history = store.history(Provider::Codex, &account.id, 1000).unwrap();
    assert_eq!(history.len(), 1000);
    assert_eq!(history[0].observed_at, 1001);
    assert_eq!(history.last().unwrap().observed_at, 2);
}

#[test]
fn sqlite_replaces_a_reading_at_the_same_timestamp() {
    let mut store = SqliteStore::memory().unwrap();
    let account = interquota_core::Account {
        provider: Provider::Codex,
        id: "local:codex".to_owned(),
        label: None,
        source: AccountSource::Local,
        status: AccountStatus::Ready,
        updated_at: 1,
        error: None,
    };
    let mut reading = Reading {
        provider: account.provider,
        account_id: account.id.clone(),
        observed_at: 1,
        account_label: None,
        plan: None,
        windows: vec![UsageWindow::new("5h", Some(80), None)],
        note: None,
    };
    store.save(&account, Some(&reading)).unwrap();
    reading.windows[0].remaining_percent = Some(60);
    store.save(&account, Some(&reading)).unwrap();
    let history = store.history(account.provider, &account.id, 100).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].windows[0].remaining_percent, Some(60));
}

#[test]
fn sqlite_rejects_cross_account_readings_without_saving_metadata() {
    let mut store = SqliteStore::memory().unwrap();
    let account = interquota_core::Account {
        provider: Provider::Codex,
        id: "local:codex".to_owned(),
        label: None,
        source: AccountSource::Local,
        status: AccountStatus::Ready,
        updated_at: 1,
        error: None,
    };
    let reading = Reading {
        provider: Provider::Codex,
        account_id: "another-account".to_owned(),
        observed_at: 1,
        account_label: None,
        plan: None,
        windows: Vec::new(),
        note: None,
    };
    assert!(matches!(
        store.save(&account, Some(&reading)),
        Err(StoreError::MismatchedReading)
    ));
    assert_eq!(store.accounts().unwrap(), Vec::new());
}

#[test]
fn sqlite_refuses_a_newer_schema_without_modifying_it() {
    let file = TempFile::new();
    let db = rusqlite::Connection::open(&file.0).unwrap();
    db.execute_batch("PRAGMA user_version=99;").unwrap();
    drop(db);
    assert!(matches!(
        SqliteStore::open(&file.0),
        Err(StoreError::NewerSchema(99))
    ));
    let db = rusqlite::Connection::open(&file.0).unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        99
    );
}

#[test]
fn sqlite_reports_corrupt_records_after_reopening_an_existing_database() {
    let file = TempFile::new();
    drop(SqliteStore::open(&file.0).unwrap());
    let db = rusqlite::Connection::open(&file.0).unwrap();
    db.execute(
        "INSERT INTO accounts(provider,account_id,metadata) VALUES (?1, ?2, ?3)",
        rusqlite::params!["codex", "local:codex", "not json"],
    )
    .unwrap();
    db.execute(
        "INSERT INTO readings VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params!["codex", "local:codex", 1, "not json"],
    )
    .unwrap();
    drop(db);
    let store = SqliteStore::open(&file.0).unwrap();
    assert!(matches!(store.accounts(), Err(StoreError::Data(_))));
    assert!(matches!(
        store.latest(Provider::Codex, "local:codex"),
        Err(StoreError::Data(_))
    ));
    assert!(matches!(
        store.history(Provider::Codex, "local:codex", 1),
        Err(StoreError::Data(_))
    ));
    assert!(store.latest(Provider::Codex, "missing").unwrap().is_none());
}

#[test]
fn sqlite_surfaces_wrong_column_types_and_rolls_back_failed_readings() {
    let file = TempFile::new();
    drop(SqliteStore::open(&file.0).unwrap());
    let db = rusqlite::Connection::open(&file.0).unwrap();
    db.execute(
        "INSERT INTO accounts(provider,account_id,metadata) VALUES (?1, ?2, ?3)",
        rusqlite::params!["codex", "bad", &[0xff_u8][..]],
    )
    .unwrap();
    db.execute(
        "INSERT INTO readings VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params!["codex", "bad", 1, &[0xff_u8][..]],
    )
    .unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_reading BEFORE INSERT ON readings
         BEGIN SELECT RAISE(ABORT, 'test failure'); END;
         CREATE TRIGGER fail_account BEFORE INSERT ON accounts
         WHEN NEW.account_id = 'fail'
         BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
    )
    .unwrap();
    drop(db);
    let mut store = SqliteStore::open(&file.0).unwrap();
    assert!(matches!(store.accounts(), Err(StoreError::Database(_))));
    assert!(matches!(
        store.latest(Provider::Codex, "bad"),
        Err(StoreError::Database(_))
    ));
    assert!(matches!(
        store.history(Provider::Codex, "bad", 1),
        Err(StoreError::Database(_))
    ));

    let account = interquota_core::Account {
        provider: Provider::Codex,
        id: "new".to_owned(),
        label: None,
        source: AccountSource::Local,
        status: AccountStatus::Ready,
        updated_at: 1,
        error: None,
    };
    let reading = Reading {
        provider: Provider::Codex,
        account_id: account.id.clone(),
        observed_at: 1,
        account_label: None,
        plan: None,
        windows: Vec::new(),
        note: None,
    };
    assert!(matches!(
        store.save(&account, Some(&reading)),
        Err(StoreError::Database(_))
    ));
    let mut failing_account = account;
    failing_account.id = "fail".to_owned();
    assert!(matches!(
        store.save(&failing_account, None),
        Err(StoreError::Database(_))
    ));
    drop(store);
    let db = rusqlite::Connection::open(&file.0).unwrap();
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM accounts WHERE account_id='new'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[derive(Default)]
struct MemorySecrets(Mutex<HashMap<(Provider, String), String>>);

impl SecretStore for MemorySecrets {
    fn put(&self, provider: Provider, id: &str, secret: &str) -> Result<(), ReadError> {
        self.0
            .lock()
            .unwrap()
            .insert((provider, id.to_owned()), secret.to_owned());
        Ok(())
    }

    fn get(&self, provider: Provider, id: &str) -> Result<Option<String>, ReadError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(&(provider, id.to_owned()))
            .cloned())
    }

    fn delete(&self, provider: Provider, id: &str) -> Result<(), ReadError> {
        self.0.lock().unwrap().remove(&(provider, id.to_owned()));
        Ok(())
    }
}

#[tokio::test]
async fn repeat_import_counts_only_new_accounts_even_with_duplicate_sources() {
    let mut fixture = Fixture::new();
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let path = "/fixture/.grok/auth.json";
    let first = json!({"key": "fixture", "principal_id": "first"});
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({"config": {"creditUsagePercent": 25, "subscriptionTier": "SUBSCRIPTION_TIER_FREE"}}),
    );
    let single = json!({"first": first, "duplicate": first});
    let mut both = single.clone();
    both["second"] = json!({"key": "second-fixture", "principal_id": "second"});
    for (entries, expected) in [
        (&single, (1, 0)),
        (&single, (0, 1)),
        (&both, (1, 1)),
        (&both, (0, 2)),
    ] {
        fixture.files.add(path, entries);
        let report = service
            .import_local(Provider::Grok, &fixture.context())
            .await
            .unwrap();
        assert_eq!((report.imported, report.existing), expected);
        assert_eq!(report.issues, Vec::<ReadError>::new());
    }
    assert_eq!(service.into_repository().accounts().unwrap().len(), 2);
}

#[tokio::test]
async fn import_keeps_distinct_grok_accounts_when_one_entry_is_invalid() {
    let mut fixture = Fixture::new();
    fixture.files.add("/fixture/.grok/auth.json", &json!({
        "first": { "key": "first-fixture", "principal_id": "first", "email": "first@example.invalid" },
        "second": { "key": "second-fixture", "principal_id": "second", "email": "second@example.invalid" },
        "bad": { "email": "missing-token@example.invalid" }
    }));
    fixture.http.answer(
        "https://cli-chat-proxy.grok.com/v1/billing",
        json!({
            "config": { "creditUsagePercent": 25, "subscriptionTier": "SUBSCRIPTION_TIER_FREE" }
        }),
    );
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let report = service
        .import_local(Provider::Grok, &fixture.context())
        .await
        .unwrap();
    assert_eq!(report.imported, 2);
    assert_eq!(report.issues.len(), 1);
    let store = service.into_repository();
    let accounts = store.accounts().unwrap();
    assert_eq!(accounts.len(), 2);
    assert_ne!(accounts[0].id, accounts[1].id);
    assert!(
        accounts
            .iter()
            .any(|account| account.label.as_deref() == Some("first@example.invalid"))
    );
    assert!(
        accounts
            .iter()
            .any(|account| account.label.as_deref() == Some("second@example.invalid"))
    );
    for account in accounts {
        assert_eq!(
            store
                .latest(Provider::Grok, &account.id)
                .unwrap()
                .unwrap()
                .windows[0]
                .remaining_percent,
            Some(75)
        );
    }
}

fn codex_login(workspace: &str, token: &str) -> Value {
    {
        json!({"tokens":{
            "access_token": token,
            "id_token": jwt(&json!({
                "email": "same@example.invalid",
                "sub": "one-user",
                "https://api.openai.com/auth": {"chatgpt_account_id": workspace}
            }))
        }})
    }
}

fn codex_remaining(store: &SqliteStore, id: &str) -> Option<u8> {
    store.latest(Provider::Codex, id).unwrap().unwrap().windows[0].remaining_percent
}

#[tokio::test]
async fn missing_local_sign_in_is_reported_and_a_switched_account_cannot_refresh() {
    let mut fixture = Fixture::new();
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let report = service
        .import_local(Provider::Codex, &fixture.context())
        .await
        .unwrap();
    assert_eq!((report.imported, report.existing), (0, 0));
    assert_eq!(report.issues.len(), 1);
    assert_eq!(report.issues[0].status, AccountStatus::Missing);

    let path = "/fixture/.codex/auth.json";
    fixture.http.answer(
        "https://chatgpt.com/backend-api/wham/usage",
        json!({"rate_limit":{"primary_window":{"used_percent":10}}}),
    );
    fixture
        .files
        .add(path, &codex_login("personal-workspace", "first"));
    service
        .import_local(Provider::Codex, &fixture.context())
        .await
        .unwrap();
    let store = service.into_repository();
    let first = store.accounts().unwrap().pop().unwrap();
    fixture
        .files
        .add(path, &codex_login("another-workspace-entirely", "second"));
    let mut service = UsageService::new(store);
    let refreshed = service
        .refresh_account(
            Provider::Codex,
            &first.id,
            &MemorySecrets::default(),
            &fixture.context(),
        )
        .await
        .unwrap();
    assert_eq!(refreshed.status, AccountStatus::Missing);
    let store = service.into_repository();
    assert_eq!(codex_remaining(&store, &first.id), Some(90));
}

#[tokio::test]
async fn local_account_switch_and_disconnect_survive_reopening_the_database() {
    let mut fixture = Fixture::new();
    let path = "/fixture/.codex/auth.json";
    let file = TempFile::new();
    let disk = || SqliteStore::open(&file.0).unwrap();
    let url = "https://chatgpt.com/backend-api/wham/usage";
    fixture.http.answer(
        url,
        json!({"rate_limit":{"primary_window":{"used_percent":10}}}),
    );
    let secrets = MemorySecrets::default();
    let mut service = UsageService::new(disk());
    fixture
        .files
        .add(path, &codex_login("personal-workspace", "original"));
    let report = service
        .import_local(Provider::Codex, &fixture.context())
        .await
        .unwrap();
    assert_eq!((report.imported, report.existing), (1, 0));
    fixture
        .files
        .add(path, &codex_login("personal-workspace", "rotated"));
    let report = service
        .import_local(Provider::Codex, &fixture.context())
        .await
        .unwrap();
    assert_eq!((report.imported, report.existing), (0, 1));
    let first = service.into_repository().accounts().unwrap().pop().unwrap();
    fixture.http.answer(
        url,
        json!({"rate_limit":{"primary_window":{"used_percent":55}}}),
    );
    fixture.files.add(
        path,
        &codex_login("business-workspace-distinct", "business"),
    );
    let mut service = UsageService::new(disk());
    let report = service
        .import_local(Provider::Codex, &fixture.context())
        .await
        .unwrap();
    assert_eq!((report.imported, report.existing), (1, 0));
    let stored = service.into_repository();
    let accounts = stored.accounts().unwrap();
    assert_eq!(accounts.len(), 2);
    let second = accounts
        .into_iter()
        .find(|account| account.id != first.id)
        .unwrap();
    assert_ne!(first.label, second.label);
    assert_eq!(codex_remaining(&stored, &first.id), Some(90));
    assert_eq!(codex_remaining(&stored, &second.id), Some(45));
    let mut service = UsageService::new(stored);
    service
        .disconnect(Provider::Codex, &first.id, &secrets)
        .unwrap();
    assert!(secrets.0.lock().unwrap().is_empty());
    drop(service);
    let mut service = UsageService::new(disk());
    let refreshed = service
        .refresh_account(Provider::Codex, &second.id, &secrets, &fixture.context())
        .await
        .unwrap();
    assert_eq!(refreshed.status, AccountStatus::Ready);
    assert!(
        service
            .refresh_account(Provider::Codex, &first.id, &secrets, &fixture.context())
            .await
            .is_err()
    );
    let stored = service.into_repository();
    assert_eq!(stored.accounts().unwrap().len(), 1);
    assert_eq!(
        stored
            .history(Provider::Codex, &first.id, 10)
            .unwrap()
            .len(),
        1
    );
    let mut service = UsageService::new(stored);
    fixture
        .files
        .add(path, &codex_login("personal-workspace", "new-session"));
    let report = service
        .import_local(Provider::Codex, &fixture.context())
        .await
        .unwrap();
    assert_eq!((report.imported, report.existing), (1, 0));
    assert_eq!(service.into_repository().accounts().unwrap().len(), 2);
}

#[tokio::test]
async fn import_persists_identity_when_usage_is_rejected() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.grok/auth.json",
        &json!({
            "first": { "key": "fixture-token", "email": "first@example.invalid" }
        }),
    );
    fixture.http.replies.insert(
        "https://cli-chat-proxy.grok.com/v1/billing".to_owned(),
        Reply {
            status: 401,
            body: Value::Null,
            challenge: false,
        },
    );
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let report = service
        .import_local(Provider::Grok, &fixture.context())
        .await
        .unwrap();
    assert_eq!(report.imported, 1);
    assert_eq!(report.issues[0].status, AccountStatus::Unauthorized);
    let store = service.into_repository();
    let account = store.accounts().unwrap().pop().unwrap();
    assert_eq!(account.label.as_deref(), Some("first@example.invalid"));
    assert_eq!(account.status, AccountStatus::Unauthorized);
    assert!(store.latest(Provider::Grok, &account.id).unwrap().is_none());
}

#[tokio::test]
async fn open_code_key_is_scoped_in_the_secret_store_and_removed_on_disconnect() {
    use interquota_core::connection::ConnectedAccount;

    let mut fixture = Fixture::new();
    fixture.http.answer(
        "https://opencode.ai/zen/go/v1/usage",
        json!({
            "usage": {"weekly":{"percent":30.0}}
        }),
    );
    let secrets = MemorySecrets::default();
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let key = ConnectedAccount::from_opencode_key("first-fixture-secret", &fixture.context())
        .await
        .unwrap();
    let first = service
        .save_connection(key, &secrets, fixture.clock.unix_seconds())
        .unwrap();
    let key = ConnectedAccount::from_opencode_key("second-fixture-secret", &fixture.context())
        .await
        .unwrap();
    let second = service
        .save_connection(key, &secrets, fixture.clock.unix_seconds())
        .unwrap();
    assert_eq!(first.source, AccountSource::Connected);
    assert_eq!(first.status, AccountStatus::Ready);
    assert!(!format!("{first:?}").contains("first-fixture-secret"));
    service
        .disconnect(Provider::OpencodeGo, &first.id, &secrets)
        .unwrap();
    assert!(
        secrets
            .get(Provider::OpencodeGo, &first.id)
            .unwrap()
            .is_none()
    );
    assert!(
        secrets
            .get(Provider::OpencodeGo, &second.id)
            .unwrap()
            .is_some()
    );
    let store = service.into_repository();
    assert_eq!(store.accounts().unwrap(), vec![second]);
    assert!(
        store
            .latest(Provider::OpencodeGo, &first.id)
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn claude_browser_connect_and_refresh_use_the_mocked_token_and_profile() {
    use interquota_core::connection::{ConnectAttempt, ConnectionError};

    let mut fixture = Fixture::new();
    let attempt = ConnectAttempt::begin(Provider::Claude, &fixture.http)
        .await
        .unwrap();
    assert!(attempt.needs_code());
    assert!(matches!(
        attempt
            .complete(&fixture.context(), Some("example#wrong-state"))
            .await,
        Err(ConnectionError::InvalidCallback)
    ));

    let token_url = "https://platform.claude.com/v1/oauth/token";
    fixture.http.answer(
        token_url,
        json!({
            "access_token":"original-access", "refresh_token":"refresh-one", "expires_in":10
        }),
    );
    fixture.http.answer(
        "https://api.anthropic.com/api/oauth/profile",
        json!({
            "account":{"uuid":"example-uuid", "email":"person@example.invalid"}
        }),
    );
    fixture.http.answer(
        "https://api.anthropic.com/api/oauth/usage",
        json!({"five_hour":{"utilization":20}}),
    );
    let attempt = ConnectAttempt::begin(Provider::Claude, &fixture.http)
        .await
        .unwrap();
    let account = attempt
        .complete(&fixture.context(), Some("fixture-code"))
        .await
        .unwrap();
    let secrets = MemorySecrets::default();
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let saved = service
        .save_connection(account, &secrets, fixture.clock.unix_seconds())
        .unwrap();
    assert_eq!(saved.label.as_deref(), Some("person@example.invalid"));

    fixture.http.answer(
        token_url,
        json!({"access_token":"renewed-access", "expires_in":3600}),
    );
    let refreshed = service
        .refresh_account(Provider::Claude, &saved.id, &secrets, &fixture.context())
        .await
        .unwrap();
    assert_eq!(refreshed.status, AccountStatus::Ready);
    let stored = secrets.get(Provider::Claude, &saved.id).unwrap().unwrap();
    assert!(stored.contains("renewed-access"));
    assert!(stored.contains("refresh-one"));
    fixture.http.replies.insert(
        "https://api.anthropic.com/api/oauth/usage".to_owned(),
        Reply {
            status: 401,
            body: Value::Null,
            challenge: false,
        },
    );
    fixture.http.replies.insert(
        token_url.to_owned(),
        Reply {
            status: 400,
            body: json!({"error":"invalid_grant"}),
            challenge: false,
        },
    );
    let failed = service
        .refresh_account(Provider::Claude, &saved.id, &secrets, &fixture.context())
        .await
        .unwrap();
    assert_eq!(failed.status, AccountStatus::Unauthorized);
    assert!(
        service
            .into_repository()
            .latest(Provider::Claude, &saved.id)
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn opencode_keys_with_bad_shapes_are_rejected_before_any_request() {
    use interquota_core::connection::{ConnectedAccount, ConnectionError};

    let fixture = Fixture::new();
    let long = "k".repeat(4097);
    for key in [
        "",
        "   ",
        "two words",
        "tab\tkey",
        "bell\u{7}",
        long.as_str(),
    ] {
        assert!(matches!(
            ConnectedAccount::from_opencode_key(key, &fixture.context()).await,
            Err(ConnectionError::InvalidKey)
        ));
    }
}

#[tokio::test]
async fn connected_refresh_reports_missing_invalid_and_unrenewable_sign_ins() {
    use interquota_core::connection::ConnectAttempt;

    let mut fixture = Fixture::new();
    let token_url = "https://platform.claude.com/v1/oauth/token";
    let usage_url = "https://api.anthropic.com/api/oauth/usage";
    fixture.http.answer(
        token_url,
        json!({"access_token":"access", "refresh_token":"refresh", "expires_in":3600}),
    );
    fixture.http.answer(
        "https://api.anthropic.com/api/oauth/profile",
        json!({"account":{"uuid":"example-uuid", "email":"person@example.invalid"}}),
    );
    fixture
        .http
        .answer(usage_url, json!({"five_hour":{"utilization":20}}));
    let account = ConnectAttempt::begin(Provider::Claude, &fixture.http)
        .await
        .unwrap()
        .complete(&fixture.context(), Some("fixture-code"))
        .await
        .unwrap();
    let secrets = MemorySecrets::default();
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let saved = service
        .save_connection(account, &secrets, fixture.clock.unix_seconds())
        .unwrap();
    let saved_secret = secrets.get(Provider::Claude, &saved.id).unwrap().unwrap();
    fixture.http.replies.insert(
        usage_url.to_owned(),
        Reply {
            status: 401,
            body: Value::Null,
            challenge: false,
        },
    );

    let cases = [
        (
            Reply {
                status: 500,
                body: Value::Null,
                challenge: false,
            },
            AccountStatus::Unavailable,
            "Could not renew this sign-in",
        ),
        (
            Reply {
                status: 200,
                body: json!({"refresh_token":"no-access"}),
                challenge: false,
            },
            AccountStatus::InvalidData,
            "Provider returned invalid renewed credentials",
        ),
    ];
    for (reply, status, message) in cases {
        fixture.http.replies.insert(token_url.to_owned(), reply);
        let failed = service
            .refresh_account(Provider::Claude, &saved.id, &secrets, &fixture.context())
            .await
            .unwrap();
        assert_eq!(failed.status, status, "{message}");
        assert_eq!(failed.error.as_deref(), Some(message));
        // A failed renewal keeps the saved sign-in for the next attempt.
        assert_eq!(
            secrets.get(Provider::Claude, &saved.id).unwrap().as_deref(),
            Some(saved_secret.as_str())
        );
    }

    secrets
        .put(Provider::Claude, &saved.id, "not json")
        .unwrap();
    let invalid = service
        .refresh_account(Provider::Claude, &saved.id, &secrets, &fixture.context())
        .await
        .unwrap();
    assert_eq!(invalid.status, AccountStatus::InvalidData);
    assert_eq!(
        invalid.error.as_deref(),
        Some("Saved credentials are invalid")
    );

    secrets.delete(Provider::Claude, &saved.id).unwrap();
    let missing = service
        .refresh_account(Provider::Claude, &saved.id, &secrets, &fixture.context())
        .await
        .unwrap();
    assert_eq!(missing.status, AccountStatus::Unauthorized);
    assert_eq!(
        missing.error.as_deref(),
        Some("No saved credential. Sign in again.")
    );
}

#[tokio::test]
async fn copilot_connect_and_refresh_use_quota_snapshots_without_exchanging_a_token() {
    use interquota_core::connection::ConnectAttempt;

    let mut fixture = Fixture::new();
    fixture.http.answer(
        "https://github.com/login/device/code",
        json!({"device_code":"fixture-code", "user_code":"ABCD-EFGH"}),
    );
    fixture.http.answer(
        "https://github.com/login/oauth/access_token",
        json!({"access_token":"github-fixture"}),
    );
    fixture.http.answer(
        "https://api.github.com/user",
        json!({"id":123, "login":"fixture-user"}),
    );
    fixture.http.answer(
        "https://api.github.com/user/emails",
        json!([{"primary":true, "email":"person@example.invalid"}]),
    );
    let usage_url = "https://api.github.com/copilot_internal/user";
    fixture.http.answer(
        usage_url,
        json!({
            "quota_reset_date":"2026-12-01",
            "quota_snapshots":{
                "chat":{"percent_remaining":80},
                "premium_models":{"entitlement":300, "remaining":75}
            }
        }),
    );

    let provider = Provider::GithubCopilot;
    let attempt = ConnectAttempt::begin(provider, &fixture.http)
        .await
        .unwrap();
    assert_eq!(attempt.user_code(), Some("ABCD-EFGH"));
    assert!(attempt.url().starts_with("https://"));
    let account = attempt.complete(&fixture.context(), None).await.unwrap();
    let secrets = MemorySecrets::default();
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    let saved = service
        .save_connection(account, &secrets, fixture.clock.unix_seconds())
        .unwrap();
    assert_eq!(saved.label.as_deref(), Some("person@example.invalid"));
    assert_eq!(saved.status, AccountStatus::Ready);
    let refreshed = service
        .refresh_account(provider, &saved.id, &secrets, &fixture.context())
        .await
        .unwrap();
    assert_eq!(refreshed.status, AccountStatus::Ready);
    assert_github_requests(&fixture.http.calls.lock().unwrap(), usage_url);

    for (status, body, expected) in [
        (403, Value::Null, AccountStatus::Unauthorized),
        (
            200,
            json!({"quota_snapshots":{}}),
            AccountStatus::InvalidData,
        ),
    ] {
        fixture.http.replies.insert(
            usage_url.to_owned(),
            Reply {
                status,
                body,
                challenge: false,
            },
        );
        let failed = service
            .refresh_account(provider, &saved.id, &secrets, &fixture.context())
            .await
            .unwrap();
        assert_eq!(failed.status, expected);
    }
    let reading = service
        .into_repository()
        .latest(provider, &saved.id)
        .unwrap()
        .unwrap();
    let reset = Some(1_796_083_200);
    assert_eq!(
        reading.windows,
        [
            UsageWindow::new("Completions", None, reset),
            UsageWindow::new("Chat", Some(80), reset),
            UsageWindow::new("Premium", Some(25), reset),
        ]
    );
}

/// Checks the GitHub profile headers and that both usage reads used the token.
fn assert_github_requests(calls: &[RecordedRequest], usage_url: &str) {
    for endpoint in [
        "https://api.github.com/user",
        "https://api.github.com/user/emails",
    ] {
        let (_, headers) = calls.iter().find(|(url, _)| url == endpoint).unwrap();
        assert!(
            !headers
                .iter()
                .any(|(name, _)| *name == "x-github-api-version")
        );
        assert!(
            headers.iter().any(|(name, value)| {
                *name == "accept" && value == "application/vnd.github+json"
            })
        );
    }
    let usage_calls: Vec<_> = calls.iter().filter(|(url, _)| url == usage_url).collect();
    assert_eq!(usage_calls.len(), 2);
    assert!(usage_calls.iter().all(|(_, headers)| {
        headers
            .iter()
            .any(|(name, value)| *name == "authorization" && value == "token github-fixture")
    }));
}

#[tokio::test]
async fn connecting_an_imported_key_promotes_the_account_without_duplicating_it() {
    use interquota_core::connection::ConnectedAccount;

    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.local/share/opencode-console/credential.json",
        &json!({"access": "fixture-key"}),
    );
    fixture.http.answer(
        "https://opencode.ai/zen/go/v1/usage",
        json!({"usage":{"weekly":{"percent":30.0}}}),
    );
    let provider = Provider::OpencodeGo;
    let secrets = MemorySecrets::default();
    let mut service = UsageService::new(SqliteStore::memory().unwrap());
    service
        .import_local(provider, &fixture.context())
        .await
        .unwrap();
    let store = service.into_repository();
    let imported = store.accounts().unwrap().pop().unwrap();

    let mut service = UsageService::new(store);
    let account = ConnectedAccount::from_opencode_key("fixture-key", &fixture.context())
        .await
        .unwrap();
    let saved = service
        .save_connection(account, &secrets, fixture.clock.unix_seconds())
        .unwrap();
    assert_eq!(saved.id, imported.id);

    let report = service
        .import_local(provider, &fixture.context())
        .await
        .unwrap();
    assert_eq!((report.imported, report.existing), (0, 1));
    assert_eq!(service.into_repository().accounts().unwrap(), vec![saved]);
    assert!(secrets.get(provider, &imported.id).unwrap().is_some());
}

#[test]
fn account_schema_upgrade_preserves_earlier_readings_and_excludes_failed_placeholders() {
    let file = TempFile::new();
    let database = rusqlite::Connection::open(&file.0).unwrap();
    database
        .execute_batch(
            "CREATE TABLE accounts (
            provider TEXT NOT NULL, account_id TEXT NOT NULL, metadata TEXT NOT NULL,
            PRIMARY KEY(provider, account_id)
        );
        CREATE TABLE readings (
            provider TEXT NOT NULL, account_id TEXT NOT NULL, observed_at INTEGER NOT NULL,
            data TEXT NOT NULL, PRIMARY KEY(provider, account_id, observed_at)
        );
        PRAGMA user_version=1;",
        )
        .unwrap();
    for (provider, id, status) in [
        ("grok", "local:grok", "ready"),
        ("claude", "local:claude", "missing"),
    ] {
        let metadata = json!({
            "provider": provider, "id": id, "label": null, "source": "local", "status": status, "updated_at": 1,
        });
        database
            .execute(
                "INSERT INTO accounts VALUES (?1,?2,?3)",
                rusqlite::params![provider, id, metadata.to_string()],
            )
            .unwrap();
    }
    let reading = Reading {
        provider: Provider::Grok,
        account_id: "local:grok".to_owned(),
        account_label: None,
        plan: None,
        observed_at: 1,
        windows: vec![],
        note: None,
    };
    database
        .execute(
            "INSERT INTO readings VALUES ('grok','local:grok',1,?1)",
            [serde_json::to_string(&reading).unwrap()],
        )
        .unwrap();
    drop(database);

    let store = SqliteStore::open(&file.0).unwrap();
    let accounts = store.accounts().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].id, "local:grok");
    assert_eq!(
        store.latest(Provider::Grok, "local:grok").unwrap(),
        Some(reading)
    );
}

#[test]
fn cursor_ide_reads_only_the_supported_credential_fields_from_sqlite() {
    let file = TempFile::new();
    let db = rusqlite::Connection::open(&file.0).unwrap();
    db.execute_batch(
        "CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT);
         INSERT INTO ItemTable VALUES
          ('cursorAuth/accessToken','fixture-access'),
          ('cursorAuth/cachedEmail','someone@example.invalid'),
          ('cursorAuth/refreshToken','fixture-provider-owned-refresh');",
    )
    .unwrap();
    let before = std::fs::read(&file.0).unwrap();
    let auth = OsFiles.read_cursor_auth(&file.0).unwrap().unwrap();
    assert_eq!(
        auth,
        json!({"accessToken":"fixture-access","email":"someone@example.invalid"})
    );
    assert_eq!(std::fs::read(&file.0).unwrap(), before);
}

fn reopen_early_account_database(file: &TempFile) -> SqliteStore {
    let db = rusqlite::Connection::open(&file.0).unwrap();
    db.execute_batch("PRAGMA user_version=2;").unwrap();
    drop(db);
    SqliteStore::open(&file.0).unwrap()
}

#[tokio::test]
async fn early_codex_import_refreshes_without_reimport_and_keeps_both_histories() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.codex/auth.json",
        &codex_login("workspace", "rotated"),
    );
    fixture.http.answer(
        "https://chatgpt.com/backend-api/wham/usage",
        json!({"rate_limit":{"primary_window":{"used_percent":10}}}),
    );
    let context = fixture.context();
    let session = local_reader(Provider::Codex)
        .unwrap()
        .scan(&context)
        .unwrap()
        .pop()
        .unwrap()
        .unwrap();
    let file = TempFile::new();
    let mut db = SqliteStore::open(&file.0).unwrap();
    let original = session.id.replace("account:", "local:");
    let mut account = Account {
        provider: Provider::Codex,
        id: original.clone(),
        label: Some(session.label),
        source: AccountSource::Local,
        status: AccountStatus::Missing,
        updated_at: 1,
        error: Some("This account is not signed in locally".to_owned()),
    };
    for observed_at in [1, 2] {
        if observed_at == 2 {
            account.id.clone_from(&session.id);
            account.status = AccountStatus::Ready;
            account.error = None;
        }
        let reading = Reading {
            provider: account.provider,
            account_id: account.id.clone(),
            observed_at,
            account_label: account.label.clone(),
            plan: None,
            windows: vec![],
            note: None,
        };
        db.save(&account, Some(&reading)).unwrap();
    }
    drop(db);
    let db = reopen_early_account_database(&file);
    assert_eq!(db.accounts().unwrap(), [account.clone()]);
    let mut service = UsageService::new(db);
    let refreshed = service
        .refresh_account(
            account.provider,
            &account.id,
            &MemorySecrets::default(),
            &context,
        )
        .await
        .unwrap();
    assert_eq!(refreshed.status, AccountStatus::Ready);
    drop(service);
    let db = SqliteStore::open(&file.0).unwrap();
    let history = db.history(account.provider, &account.id, 10).unwrap();
    assert_eq!(history.len(), 3);
    assert!(
        history
            .iter()
            .all(|reading| reading.account_id == account.id)
    );
    assert_eq!(db.latest(account.provider, &original).unwrap(), None);
    assert_eq!(codex_remaining(&db, &account.id), Some(90));
}

#[test]
fn legacy_ids_are_upgraded_by_provider_and_digest_even_without_a_new_import() {
    let file = TempFile::new();
    let mut db = SqliteStore::open(&file.0).unwrap();
    let hash = "a".repeat(43);
    let id = format!("account:{hash}");
    for provider in Provider::ALL.into_iter().filter(|p| p.can_read_local()) {
        let mut account = Account {
            provider,
            id: format!("local:{hash}"),
            label: Some("same@example.invalid".to_owned()),
            source: AccountSource::Local,
            status: AccountStatus::Ready,
            updated_at: 1,
            error: None,
        };
        db.save(&account, None).unwrap();
        if matches!(provider, Provider::Claude | Provider::Grok) {
            account.source = AccountSource::Connected;
            account.id.clone_from(&id);
            db.save(&account, None).unwrap();
            if provider == Provider::Grok {
                db.disable_account(provider, &account.id).unwrap();
            }
        }
    }
    drop(db);
    let db = reopen_early_account_database(&file);
    let accounts = db.accounts().unwrap();
    for provider in Provider::ALL.into_iter().filter(|p| p.can_read_local()) {
        let matching: Vec<_> = accounts.iter().filter(|a| a.provider == provider).collect();
        if provider == Provider::Grok {
            assert_eq!(matching.len(), 0);
        } else {
            assert_eq!(matching.len(), 1);
            assert_eq!(matching[0].id, id);
            assert_eq!(
                matching[0].source == AccountSource::Connected,
                provider == Provider::Claude
            );
        }
    }
}

fn mistral_billing(fixture: &mut Fixture, api_base: &str) {
    fixture.http.answer(
        &format!("{api_base}/v1/billing/subscription"),
        json!({ "plan_name": "INDIVIDUAL", "payg_enabled": true, "vibe_payg_enabled": false }),
    );
    fixture.http.answer(
        &format!("{api_base}/v1/billing/budget"),
        json!({
            "vibe_budget": {
                "usage_percentage": 40.0,
                "initial_budget": 300.0,
                "reset_at": "2026-12-01T00:00:00Z"
            },
            "api_budget": {
                "usage_percentage": 10.0,
                "initial_budget": 50.0,
                "reset_at": "2026-12-01T00:00:00Z"
            }
        }),
    );
}

fn mistral_whoami(fixture: &mut Fixture) {
    fixture.files.add(
        "/fixture/.vibe/whoami_cache.json",
        &json!({
            "oidc:v1:demo": {
                "format": 4,
                "payload": {
                    "plan_type": "chat",
                    "plan_name": "INDIVIDUAL",
                    "organization_id": "org-1",
                    "organization_name": "Acme",
                    "workspace_id": "ws-1",
                    "api_base": "https://api.mistral.ai"
                }
            }
        }),
    );
}

fn mistral_oidc_json() -> Value {
    json!({
        "version": 1,
        "issuer": "https://auth.mistral.ai",
        "client_id": "829da7e7-628f-4795-829a-8cca609c76d4",
        "audience": "https://api.mistral.ai",
        "subject": "user-1",
        "access_token": "access-token",
        "refresh_token": "refresh-token",
        "id_token": "id-token",
        "expires_at": 1_800_000_000.0,
        "id_token_expires_at": 1_800_000_000.0,
        "tenant": {
            "organization_id": "org-1",
            "workspace_id": "ws-1"
        }
    })
}

#[cfg(not(any(target_os = "macos", windows)))]
fn mistral_desktop_v2_oidc_json() -> Value {
    json!({
        "version": 2,
        "tokens": {
            "accessToken": "desktop-access",
            "idToken": "desktop-id-token",
            "expiresAt": 1_800_000_000_000i64,
            "idTokenExpiresAt": 1_800_000_000_000i64,
            "refreshToken": "desktop-refresh"
        }
    })
}

#[tokio::test]
async fn mistral_cli_oidc_reads_monthly_vibe_and_api_budgets() {
    let mut fixture = Fixture::new();
    mistral_whoami(&mut fixture);
    mistral_billing(&mut fixture, "https://api.mistral.ai");
    fixture.external.items.insert(
        (
            "ai.mistral.vibe".to_owned(),
            "cli-oidc:v1:tokens".to_owned(),
        ),
        serde_json::to_vec(&mistral_oidc_json()).unwrap(),
    );
    let usage = fixture.read(Provider::Mistral).await;
    assert_eq!(usage.plan.as_deref(), Some("Pro"));
    assert_eq!(usage.windows.len(), 2);
    assert_eq!(usage.windows[0].label, "Vibe");
    assert_eq!(usage.windows[0].remaining_percent, Some(60));
    assert_eq!(usage.windows[1].label, "API");
    assert_eq!(usage.windows[1].remaining_percent, Some(90));
    let calls = fixture.http.calls.lock().unwrap().clone();
    assert!(
        calls.iter().any(|(url, headers)| {
            url.ends_with("/v1/billing/budget")
                && headers
                    .iter()
                    .any(|(name, value)| *name == "authorization" && value == "Bearer id-token")
                && headers
                    .iter()
                    .any(|(name, value)| *name == "x-external-organization-id" && value == "org-1")
        }),
        "{calls:?}"
    );
}

#[tokio::test]
async fn mistral_prefers_oidc_over_api_key_and_uses_env_key_as_fallback() {
    let mut fixture = Fixture::new();
    mistral_whoami(&mut fixture);
    mistral_billing(&mut fixture, "https://api.mistral.ai");
    fixture.files.items.insert(
        PathBuf::from("/fixture/.vibe/.env"),
        b"MISTRAL_API_KEY=env-key\n".to_vec(),
    );
    let usage = fixture.read(Provider::Mistral).await;
    assert_eq!(usage.plan.as_deref(), Some("Pro"));
    let calls = fixture.http.calls.lock().unwrap().clone();
    assert!(
        calls.iter().any(|(_, headers)| {
            headers
                .iter()
                .any(|(name, value)| *name == "authorization" && value == "Bearer env-key")
        }),
        "{calls:?}"
    );

    fixture.http.calls.lock().unwrap().clear();
    fixture.external.items.insert(
        (
            "ai.mistral.vibe".to_owned(),
            "cli-oidc:v1:tokens".to_owned(),
        ),
        serde_json::to_vec(&mistral_oidc_json()).unwrap(),
    );
    let usage = fixture.read(Provider::Mistral).await;
    assert_eq!(usage.plan.as_deref(), Some("Pro"));
    let calls = fixture.http.calls.lock().unwrap().clone();
    assert!(
        calls.iter().any(|(_, headers)| {
            headers
                .iter()
                .any(|(name, value)| *name == "authorization" && value == "Bearer id-token")
        }),
        "{calls:?}"
    );
}

#[tokio::test]
async fn mistral_reads_oidc_token_file_store_and_regional_api_base() {
    let mut fixture = Fixture::new();
    fixture.files.add(
        "/fixture/.vibe/whoami_cache.json",
        &json!({
            "oidc:v1:demo": {
                "payload": {
                    "plan_name": "TEAM",
                    "organization_id": "org-eu",
                    "organization_name": "EU Org",
                    "workspace_id": "ws-eu",
                    "api_base": "https://api.eu.mistral.ai"
                }
            }
        }),
    );
    mistral_billing(&mut fixture, "https://api.eu.mistral.ai");
    let mut tokens = mistral_oidc_json();
    tokens["tenant"]["organization_id"] = json!("org-eu");
    tokens["tenant"]["workspace_id"] = json!("ws-eu");
    fixture.files.add(
        "/fixture/.vibe/oidc_tokens.json",
        &json!({
            "version": 1,
            "entries": {
                "cli-oidc:v1:tokens": tokens.to_string()
            }
        }),
    );
    let usage = fixture.read(Provider::Mistral).await;
    assert_eq!(usage.plan.as_deref(), Some("Pro"));
    let calls = fixture.http.calls.lock().unwrap().clone();
    assert!(
        calls
            .iter()
            .any(|(url, _)| url.starts_with("https://api.eu.mistral.ai/")),
        "{calls:?}"
    );
}

#[tokio::test]
async fn mistral_keeps_plan_when_budget_is_forbidden() {
    let mut fixture = Fixture::new();
    mistral_whoami(&mut fixture);
    fixture.files.items.insert(
        PathBuf::from("/fixture/.vibe/.env"),
        b"MISTRAL_API_KEY=env-key\n".to_vec(),
    );
    fixture.http.answer(
        "https://api.mistral.ai/v1/billing/subscription",
        json!({ "plan_name": "FREE" }),
    );
    fixture.http.replies.insert(
        "https://api.mistral.ai/v1/billing/budget".to_owned(),
        Reply {
            status: 403,
            body: json!({ "detail": "forbidden" }),
            challenge: false,
        },
    );
    let usage = fixture.read(Provider::Mistral).await;
    assert_eq!(usage.plan.as_deref(), Some("Free"));
    assert_eq!(usage.windows, []);
    assert_eq!(usage.note.as_deref(), Some("Usage budget unavailable"));
}

#[tokio::test]
async fn mistral_reports_missing_login_without_desktop_or_cli() {
    let fixture = Fixture::new();
    let error = local_reader(Provider::Mistral)
        .unwrap()
        .read(&fixture.context())
        .await
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::Missing);
}

#[cfg(not(any(target_os = "macos", windows)))]
fn seal_vibe_desktop_tokens(plain: &[u8], password: &[u8]) -> String {
    use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
    use pbkdf2::pbkdf2_hmac;
    use sha1::Sha1;

    let mut key = [0u8; 16];
    pbkdf2_hmac::<Sha1>(password, b"saltysalt", 1, &mut key);
    let mut sealed = b"v11".to_vec();
    sealed.extend(
        cbc::Encryptor::<aes::Aes128>::new(&key.into(), &[b' '; 16].into())
            .encrypt_padded_vec::<Pkcs7>(plain),
    );
    base64::engine::general_purpose::STANDARD.encode(sealed)
}

#[cfg(not(any(target_os = "macos", windows)))]
#[tokio::test]
async fn mistral_desktop_sign_in_is_imported_without_cli() {
    let mut fixture = Fixture::new();
    mistral_whoami(&mut fixture);
    mistral_billing(&mut fixture, "https://api.mistral.ai");
    let sealed = seal_vibe_desktop_tokens(
        mistral_desktop_v2_oidc_json().to_string().as_bytes(),
        b"desktop-secret",
    );
    fixture.files.add(
        "/fixture/.config/le-chat-desktop/config.json",
        &json!({
            "lastOrganizationId": "org-1",
            "authOidcTokens": {
                "kind": "encrypted",
                "value": sealed
            }
        }),
    );
    fixture
        .external
        .safe_storage
        .insert("le-chat-desktop".to_owned(), b"desktop-secret".to_vec());
    let usage = fixture.read(Provider::Mistral).await;
    assert_eq!(usage.plan.as_deref(), Some("Pro"));
    assert_eq!(usage.windows[0].remaining_percent, Some(60));
    let calls = fixture.http.calls.lock().unwrap().clone();
    assert!(
        calls.iter().any(|(_, headers)| {
            headers
                .iter()
                .any(|(name, value)| *name == "authorization" && value == "Bearer desktop-id-token")
        }),
        "{calls:?}"
    );
}

#[cfg(not(any(target_os = "macos", windows)))]
#[tokio::test]
async fn mistral_expired_cli_does_not_block_desktop_import() {
    let mut fixture = Fixture::new();
    mistral_whoami(&mut fixture);
    mistral_billing(&mut fixture, "https://api.mistral.ai");
    let mut expired = mistral_oidc_json();
    expired["expires_at"] = json!(1_600_000_000.0);
    expired["id_token_expires_at"] = json!(1_600_000_000.0);
    expired["id_token"] = json!("expired-cli-id");
    fixture.external.items.insert(
        (
            "ai.mistral.vibe.oidc".to_owned(),
            "cli-oidc:v1:tokens".to_owned(),
        ),
        serde_json::to_vec(&expired).unwrap(),
    );
    let sealed = seal_vibe_desktop_tokens(
        mistral_desktop_v2_oidc_json().to_string().as_bytes(),
        b"desktop-secret",
    );
    fixture.files.add(
        "/fixture/.config/le-chat-desktop/config.json",
        &json!({
            "lastOrganizationId": "org-1",
            "authOidcTokens": {
                "kind": "encrypted",
                "value": sealed
            }
        }),
    );
    fixture
        .external
        .safe_storage
        .insert("le-chat-desktop".to_owned(), b"desktop-secret".to_vec());
    let reader = local_reader(Provider::Mistral).unwrap();
    let context = fixture.context();
    let sessions = reader.scan(&context).unwrap();
    assert_eq!(sessions.len(), 1);
    assert!(
        sessions[0]
            .as_ref()
            .unwrap()
            .label
            .starts_with("Vibe Desktop")
    );
    let usage = sessions
        .into_iter()
        .next()
        .unwrap()
        .unwrap()
        .usage
        .await
        .unwrap();
    assert_eq!(usage.plan.as_deref(), Some("Pro"));
    let calls = fixture.http.calls.lock().unwrap().clone();
    assert!(
        calls.iter().any(|(_, headers)| {
            headers
                .iter()
                .any(|(name, value)| *name == "authorization" && value == "Bearer desktop-id-token")
        }),
        "{calls:?}"
    );
}

#[cfg(not(any(target_os = "macos", windows)))]
#[tokio::test]
async fn mistral_cli_login_precedes_desktop_for_the_same_organization() {
    let mut fixture = Fixture::new();
    mistral_whoami(&mut fixture);
    mistral_billing(&mut fixture, "https://api.mistral.ai");
    fixture.external.items.insert(
        (
            "ai.mistral.vibe".to_owned(),
            "cli-oidc:v1:tokens".to_owned(),
        ),
        serde_json::to_vec(&mistral_oidc_json()).unwrap(),
    );
    let sealed = seal_vibe_desktop_tokens(
        mistral_desktop_v2_oidc_json().to_string().as_bytes(),
        b"desktop-secret",
    );
    fixture.files.add(
        "/fixture/.config/le-chat-desktop/config.json",
        &json!({
            "lastOrganizationId": "org-1",
            "authOidcTokens": {
                "kind": "encrypted",
                "value": sealed
            }
        }),
    );
    fixture
        .external
        .safe_storage
        .insert("le-chat-desktop".to_owned(), b"desktop-secret".to_vec());
    let reader = local_reader(Provider::Mistral).unwrap();
    let context = fixture.context();
    let sessions = reader.scan(&context).unwrap();
    assert_eq!(sessions.len(), 2);
    let ids: Vec<_> = sessions
        .iter()
        .map(|session| session.as_ref().unwrap().id.clone())
        .collect();
    assert_eq!(ids[0], ids[1]);
    assert!(sessions[0].as_ref().unwrap().label.starts_with("Vibe CLI"));
    assert!(
        sessions[1]
            .as_ref()
            .unwrap()
            .label
            .starts_with("Vibe Desktop")
    );
}
