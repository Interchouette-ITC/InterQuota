//! Isolated-home CLI smoke checks.

use std::process::Command;

use tempfile::tempdir;

fn interquota() -> Command {
    Command::new(env!("CARGO_BIN_EXE_interquota"))
}

#[test]
fn providers_list_json_uses_interquota_v1_envelope() {
    let home = tempdir().unwrap();
    let output = interquota()
        .env("INTERQUOTA_HOME", home.path())
        .args(["providers", "list", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schemaVersion"], "interquota.v1");
    assert_eq!(value["command"], "providers.list");
    assert_eq!(value["meta"]["runtime"], "cli");
    assert!(value["data"].is_array());
}

#[test]
fn doctor_runs_against_empty_home() {
    let home = tempdir().unwrap();
    let output = interquota()
        .env("INTERQUOTA_HOME", home.path())
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schemaVersion"], "interquota.v1");
    assert_eq!(value["command"], "doctor");
}

#[test]
fn completions_generate_bash() {
    let output = interquota().args(["completions", "bash"]).output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("interquota"));
}

#[test]
fn unknown_provider_exits_with_config_code() {
    let home = tempdir().unwrap();
    let output = interquota()
        .env("INTERQUOTA_HOME", home.path())
        .args(["providers", "import", "not-a-provider"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
}
