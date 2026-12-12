use super::{normalize_arch, normalize_os, platform_for, usage};
use serde_json::json;

#[test]
fn platform_metadata_matches_provider_protocol() {
    for (os, arch, expected_os, expected_arch, expected_platform) in [
        ("macos", "aarch64", "darwin", "arm64", "DARWIN_ARM64"),
        ("macos", "x86_64", "darwin", "amd64", "DARWIN_AMD64"),
        ("windows", "x86_64", "windows", "amd64", "WINDOWS_AMD64"),
        ("linux", "aarch64", "linux", "arm64", "LINUX_ARM64"),
        ("linux", "x86_64", "linux", "amd64", "LINUX_AMD64"),
    ] {
        assert_eq!(normalize_os(os), expected_os);
        assert_eq!(normalize_arch(arch), expected_arch);
        assert_eq!(platform_for(expected_os, expected_arch), expected_platform);
    }
}

#[test]
fn remaining_fractions_round_and_clamp() {
    let result = usage(
        &json!({
            "groups": [{ "displayName": "Gemini", "buckets": [
                { "window": "5h", "remainingFraction": 0.005 },
                { "window": "weekly", "remainingFraction": 2.0 }
            ] }, { "displayName": "Claude", "buckets": [
                { "window": "5h", "remainingFraction": -0.5 }
            ] }]
        }),
        None,
    );
    assert_eq!(result.windows[0].remaining_percent, Some(1));
    assert_eq!(result.windows[1].remaining_percent, Some(100));
    assert_eq!(result.windows[2].remaining_percent, Some(0));
}
