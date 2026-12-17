//! Contract checks for the `interquota.v1` robot envelope.

use interquota_core::model::{
    Account, AccountSource, AccountStatus, Provider, Reading, UsageWindow,
};
use interquota_core::robot::{
    RobotEnvelope, RobotError, RobotMeta, Runtime, SCHEMA_VERSION, robot_account_usage,
};
use serde_json::{Value, json};

const FORBIDDEN_SECRET_KEYS: &[&str] = &[
    "access",
    "refresh",
    "access_token",
    "accessToken",
    "refresh_token",
    "refreshToken",
    "password",
    "Authorization",
    "authorization",
];

fn assert_no_secret_keys(value: &Value, path: &str) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                assert!(
                    !FORBIDDEN_SECRET_KEYS.contains(&key.as_str()),
                    "forbidden credential key `{key}` at {path}"
                );
                assert_no_secret_keys(child, &format!("{path}.{key}"));
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                assert_no_secret_keys(child, &format!("{path}[{index}]"));
            }
        }
        _ => {}
    }
}

#[test]
fn envelope_serializes_required_camel_case_fields() {
    let envelope = RobotEnvelope::new(
        "usage",
        json!([]),
        vec![RobotError {
            error_code: "example".to_owned(),
            message: "example message".to_owned(),
            suggestions: vec!["interquota doctor".to_owned()],
        }],
        Runtime::Cli,
        "json",
        "2026-12-17T00:00:00Z",
    );
    let value = serde_json::to_value(&envelope).unwrap();
    assert_eq!(value["schemaVersion"], SCHEMA_VERSION);
    assert_eq!(value["generatedAt"], "2026-12-17T00:00:00Z");
    assert_eq!(value["command"], "usage");
    assert!(value["data"].is_array());
    assert_eq!(value["errors"][0]["errorCode"], "example");
    assert_eq!(value["meta"]["format"], "json");
    assert_eq!(value["meta"]["runtime"], "cli");
}

#[test]
fn schema_file_declares_interquota_v1() {
    let schema = include_str!("../../../schemas/interquota-v1.schema.json");
    let value: serde_json::Value = serde_json::from_str(schema).unwrap();
    assert_eq!(
        value["properties"]["schemaVersion"]["const"],
        "interquota.v1"
    );
    assert!(value["$defs"]["RobotAccountUsage"].is_object());
    assert!(value["$defs"]["Freshness"].is_object());
    assert!(value["$defs"]["Health"].is_object());
}

#[test]
fn meta_runtime_round_trips() {
    let meta = RobotMeta {
        format: "json".to_owned(),
        runtime: Runtime::Mcp,
    };
    let value = serde_json::to_value(meta).unwrap();
    assert_eq!(value["runtime"], "mcp");
}

#[test]
fn account_reading_and_usage_json_omit_credentials() {
    let account = Account {
        provider: Provider::Codex,
        id: "account:fixture".to_owned(),
        label: Some("alice@example.com".to_owned()),
        source: AccountSource::Connected,
        status: AccountStatus::Ready,
        updated_at: 1_700_000_000,
        error: Some("reconnect required".to_owned()),
    };
    let reading = Reading {
        provider: Provider::Codex,
        account_id: account.id.clone(),
        observed_at: 1_700_000_100,
        account_label: account.label.clone(),
        plan: Some("Pro".to_owned()),
        windows: vec![UsageWindow::new("5h", Some(42), Some(1_700_003_600))],
        note: Some("fixture note".to_owned()),
    };
    let usage = robot_account_usage(&account, Some(&reading), 1_700_000_200);
    let envelope = RobotEnvelope::new(
        "list_accounts",
        json!({
            "accounts": [account],
            "usage": [usage],
            "history": [reading],
        }),
        Vec::new(),
        Runtime::Mcp,
        "json",
        "2026-12-17T00:00:00Z",
    );

    let account_json = serde_json::to_value(&account).unwrap();
    let mut reading_json = serde_json::to_value(&reading).unwrap();
    let usage_json = serde_json::to_value(&usage).unwrap();
    let envelope_json = serde_json::to_value(&envelope).unwrap();

    assert_no_secret_keys(&account_json, "account");
    assert_no_secret_keys(&reading_json, "reading");
    assert_no_secret_keys(&usage_json, "usage");
    assert_no_secret_keys(&envelope_json, "envelope");

    reading_json.as_object_mut().unwrap().remove("plan");
    let legacy: Reading = serde_json::from_value(reading_json).unwrap();
    assert_eq!(legacy.plan, None);
}
