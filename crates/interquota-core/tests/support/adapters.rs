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
