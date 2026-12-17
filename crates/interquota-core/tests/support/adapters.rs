use super::*;
use keyring_core::{api::CredentialStoreApi, mock};

#[test]
fn filesystem_metadata_and_directory_entry_errors_are_reported() {
    let error = || std::io::Error::other("simulated failure");
    let metadata_error = file_length(Err(error())).unwrap_err();
    assert_eq!(metadata_error.status, AccountStatus::Unavailable);
    assert_eq!(metadata_error.message, "local file metadata is unavailable");
    let entry_error = collect_file_paths(std::iter::once(Err(error()))).unwrap_err();
    assert_eq!(entry_error.status, AccountStatus::Unavailable);
    assert_eq!(entry_error.message, "local directory entry cannot be read");
}

#[test]
fn http_client_initialization_reports_builder_failures() {
    let builder = reqwest::Client::builder().tls_backend_preconfigured(());
    let Err(error) = ReqwestHttp::with_builder(builder) else {
        panic!("invalid TLS backend was accepted");
    };
    assert_eq!(error.status, AccountStatus::Unavailable);
    assert_eq!(error.message, "HTTP client cannot start");
}

#[test]
fn absent_system_directory_overrides_preserve_home_defaults() {
    let mut locations = Locations::from_home(PathBuf::from("/home/test"));
    apply_directory_overrides(&mut locations, None, None);
    assert_eq!(locations.config, PathBuf::from("/home/test/.config"));
    assert_eq!(locations.data, PathBuf::from("/home/test/.local/share"));
    apply_directory_overrides(
        &mut locations,
        Some(PathBuf::from("/config")),
        Some(PathBuf::from("/data")),
    );
    assert_eq!(locations.config, PathBuf::from("/config"));
    assert_eq!(locations.data, PathBuf::from("/data"));
}

#[test]
fn credential_store_round_trips_and_isolates_accounts() {
    let store = mock::Store::new().unwrap();
    let create = |service: &str, account: &str| {
        store
            .build(service, account, None)
            .map(|inner| keyring::Entry { inner })
    };
    assert_eq!(get_secret(Provider::Codex, "alice", create).unwrap(), None);
    delete_secret(Provider::Codex, "alice", create).unwrap();
    put_secret(Provider::Codex, "alice", "one", create).unwrap();
    put_secret(Provider::Claude, "alice", "two", create).unwrap();
    put_secret(Provider::Codex, "bob", "three", create).unwrap();
    assert_eq!(
        get_secret(Provider::Codex, "alice", create)
            .unwrap()
            .as_deref(),
        Some("one")
    );
    assert_eq!(
        get_secret(Provider::Claude, "alice", create)
            .unwrap()
            .as_deref(),
        Some("two")
    );
    assert_eq!(
        get_secret(Provider::Codex, "bob", create)
            .unwrap()
            .as_deref(),
        Some("three")
    );
    delete_secret(Provider::Codex, "alice", create).unwrap();
    assert_eq!(get_secret(Provider::Codex, "alice", create).unwrap(), None);
    assert_eq!(
        get_secret(Provider::Claude, "alice", create)
            .unwrap()
            .as_deref(),
        Some("two")
    );
}

#[test]
fn credential_store_surfaces_entry_and_operation_failures() {
    let store = mock::Store::new().unwrap();
    let create = |service: &str, account: &str| {
        store
            .build(service, account, None)
            .map(|inner| keyring::Entry { inner })
    };
    let entry = store.build("interquota", "codex:alice", None).unwrap();
    let mock = entry.as_any().downcast_ref::<mock::Cred>().unwrap();
    let fail = || mock.set_error(keyring::Error::NoDefaultStore);
    fail();
    assert_eq!(
        put_secret(Provider::Codex, "alice", "test", create)
            .unwrap_err()
            .message,
        "credential store rejected the account"
    );
    fail();
    assert_eq!(
        get_secret(Provider::Codex, "alice", create)
            .unwrap_err()
            .message,
        "credential store cannot read the account"
    );
    fail();
    assert_eq!(
        delete_secret(Provider::Codex, "alice", create)
            .unwrap_err()
            .message,
        "credential store cannot remove the account"
    );
    let unavailable = |_: &str, _: &str| Err(keyring::Error::NoDefaultStore);
    assert_eq!(
        put_secret(Provider::Codex, "alice", "test", unavailable)
            .unwrap_err()
            .message,
        "credential store cannot create an entry"
    );
}

#[cfg(not(any(target_os = "macos", windows)))]
#[test]
fn external_credential_lookup_preserves_missing_and_failure_states() {
    let store = mock::Store::new().unwrap();
    let create = |service: &str, account: &str| {
        store
            .build(service, account, None)
            .map(|inner| keyring::Entry { inner })
    };
    assert_eq!(
        lookup_external_secret("provider", "alice", create).unwrap(),
        None
    );
    let entry = store.build("provider", "alice", None).unwrap();
    entry.set_secret(b"test").unwrap();
    assert_eq!(
        lookup_external_secret("provider", "alice", create)
            .unwrap()
            .as_deref(),
        Some(b"test".as_slice())
    );
    let mock = entry.as_any().downcast_ref::<mock::Cred>().unwrap();
    mock.set_error(keyring::Error::NoDefaultStore);
    assert_eq!(
        lookup_external_secret("provider", "alice", create)
            .unwrap_err()
            .message,
        "provider credential cannot be read"
    );
    let unavailable = |_: &str, _: &str| Err(keyring::Error::NoDefaultStore);
    assert_eq!(
        lookup_external_secret("provider", "alice", unavailable)
            .unwrap_err()
            .message,
        "provider credential store is unavailable"
    );
}

struct TempDb(PathBuf);

impl TempDb {
    fn new(schema: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "interquota-adapters-{}-{}.db",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        Connection::open(&path)
            .unwrap()
            .execute_batch(schema)
            .unwrap();
        Self(path)
    }

    fn missing() -> PathBuf {
        std::env::temp_dir().join(format!(
            "interquota-adapters-{}-absent.db",
            std::process::id()
        ))
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn sqlite_readers_treat_a_missing_database_as_no_sign_in() {
    let path = TempDb::missing();
    assert_eq!(
        OsFiles.read_kiro_tokens(&path).unwrap(),
        Vec::<Vec<u8>>::new()
    );
    assert_eq!(OsFiles.read_kiro_token(&path).unwrap(), None);
    assert_eq!(OsFiles.read_cursor_auth(&path).unwrap(), None);
    assert_eq!(
        OsFiles.read_opencode_credentials(&path).unwrap(),
        Vec::<serde_json::Value>::new()
    );
    let cookie = OsFiles.read_chromium_cookie(&path, &[".claude.ai"], "sessionKey");
    assert_eq!(cookie.unwrap(), None);
}

#[test]
fn sqlite_readers_report_databases_without_their_tables() {
    let db = TempDb::new("CREATE TABLE unrelated (value TEXT);");
    let kiro = OsFiles.read_kiro_tokens(&db.0).unwrap_err();
    assert_eq!(kiro.status, AccountStatus::InvalidData);
    assert_eq!(kiro.message, "Kiro database has no readable token");
    let cursor = OsFiles.read_cursor_auth(&db.0).unwrap_err();
    assert_eq!(cursor.status, AccountStatus::InvalidData);
    assert_eq!(cursor.message, "Cursor IDE state cannot be read");
    // Older OpenCode releases keep credentials in auth.json instead.
    assert_eq!(
        OsFiles.read_opencode_credentials(&db.0).unwrap(),
        Vec::<serde_json::Value>::new()
    );
    let cookie = OsFiles
        .read_chromium_cookie(&db.0, &[".claude.ai"], "sessionKey")
        .unwrap_err();
    assert_eq!(cookie.status, AccountStatus::Unavailable);
    assert_eq!(cookie.message, "app cookie store cannot be read");
}

#[test]
fn cursor_state_without_an_access_token_is_not_a_sign_in() {
    let db = TempDb::new(
        "CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT);
         INSERT INTO ItemTable VALUES ('cursorAuth/cachedEmail','someone@example.invalid');",
    );
    assert_eq!(OsFiles.read_cursor_auth(&db.0).unwrap(), None);
}

#[test]
fn opencode_rejects_unreadable_credential_rows() {
    let invalid_json = TempDb::new(
        "CREATE TABLE credential (integration_id TEXT, value TEXT, active INTEGER,
                                  time_updated INTEGER);
         INSERT INTO credential VALUES ('opencode','not json',1,1);",
    );
    let error = OsFiles
        .read_opencode_credentials(&invalid_json.0)
        .unwrap_err();
    assert_eq!(error.status, AccountStatus::InvalidData);
    assert_eq!(error.message, "OpenCode database cannot be read");
    let wrong_columns = TempDb::new("CREATE TABLE credential (id TEXT);");
    let error = OsFiles
        .read_opencode_credentials(&wrong_columns.0)
        .unwrap_err();
    assert_eq!(error.message, "OpenCode database cannot be read");
}

#[test]
fn chromium_cookies_follow_the_host_order_and_schema_version() {
    let cookies =
        "CREATE TABLE cookies (host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB);
         INSERT INTO cookies VALUES
          ('claude.ai','sessionKey','plain',X''),
          ('.claude.ai','sessionKey','',X'763130AB'),
          ('.claude.ai','other','ignored',X'');";
    let db = TempDb::new(&format!(
        "CREATE TABLE meta (key TEXT, value);
         INSERT INTO meta VALUES ('version', 24);
         {cookies}"
    ));
    let cookie = OsFiles
        .read_chromium_cookie(&db.0, &[".claude.ai", "claude.ai"], "sessionKey")
        .unwrap()
        .unwrap();
    assert_eq!(cookie.host, ".claude.ai");
    assert_eq!(cookie.encrypted, b"v10\xab");
    assert_eq!(cookie.schema, 24);
    let fallback = OsFiles
        .read_chromium_cookie(&db.0, &["missing.example", "claude.ai"], "sessionKey")
        .unwrap()
        .unwrap();
    assert_eq!(
        (fallback.host.as_str(), fallback.value.as_str()),
        ("claude.ai", "plain")
    );
    assert_eq!(
        OsFiles
            .read_chromium_cookie(&db.0, &[".claude.ai"], "absent")
            .unwrap(),
        None
    );

    for (version, schema) in [("'23'", 23), ("' 25 '", 25), ("X'00'", 0)] {
        let db = TempDb::new(&format!(
            "CREATE TABLE meta (key TEXT, value);
             INSERT INTO meta VALUES ('version', {version});
             {cookies}"
        ));
        let cookie = OsFiles
            .read_chromium_cookie(&db.0, &["claude.ai"], "sessionKey")
            .unwrap()
            .unwrap();
        assert_eq!(cookie.schema, schema, "version {version}");
    }
    let without_version = TempDb::new(&format!("CREATE TABLE meta (key TEXT, value); {cookies}"));
    let cookie = OsFiles
        .read_chromium_cookie(&without_version.0, &["claude.ai"], "sessionKey")
        .unwrap()
        .unwrap();
    assert_eq!(cookie.schema, 0);
}

#[test]
fn immutable_uris_escape_reserved_characters_and_root_windows_paths() {
    assert_eq!(
        immutable_uri(Path::new("/tmp/a%b?c#d/Cookies")),
        "file:/tmp/a%25b%3Fc%23d/Cookies?immutable=1"
    );
    assert_eq!(
        immutable_uri(Path::new(r"C:\Users\me\Cookies")),
        "file:/C:/Users/me/Cookies?immutable=1"
    );
}

#[test]
fn blocking_calls_leave_a_running_tokio_runtime() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let inside = runtime
        .block_on(async { outside_runtime(|| tokio::runtime::Handle::try_current().is_err()) });
    assert!(inside, "the call should not see the caller's runtime");
    assert!(outside_runtime(|| true));
}
