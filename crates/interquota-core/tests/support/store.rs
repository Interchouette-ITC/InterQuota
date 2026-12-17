use super::{Provider, Repository, SqliteStore, StoreError};
use rusqlite::limits::Limit;

#[test]
fn history_reports_parameter_binding_failure() {
    let store = SqliteStore::memory().unwrap();
    store
        .connection
        .set_limit(Limit::SQLITE_LIMIT_LENGTH, 10_000)
        .unwrap();
    assert!(matches!(
        store.history(Provider::Codex, &"x".repeat(10_001), 1),
        Err(StoreError::Database(_))
    ));
}
