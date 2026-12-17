//! Versioned robot DTOs shared by CLI JSON and MCP structured content.

use serde::{Deserialize, Serialize};

use crate::display::{QuotaLevel, account_label, reset_description, window_name};
use crate::model::{Account, AccountSource, AccountStatus, Provider, Reading, UsageWindow};

/// Schema version embedded in every robot envelope.
pub const SCHEMA_VERSION: &str = "interquota.v1";

/// Runtime that produced the envelope.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Runtime {
    /// Command-line client.
    Cli,
    /// MCP server.
    Mcp,
}

/// Agent-oriented health grade for remaining quota.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    /// Remaining quota is comfortable.
    Ok,
    /// At least 75% used.
    Warning,
    /// At least 90% used.
    Critical,
    /// Fully exhausted.
    Exhausted,
    /// Account cannot be used until sign-in recovers.
    Blocked,
    /// No usable remaining-percent observation.
    Unknown,
}

impl Health {
    /// Grades an account from status and the worst remaining window.
    ///
    /// # Examples
    ///
    /// ```
    /// use interquota_core::model::AccountStatus;
    /// use interquota_core::robot::Health;
    /// assert_eq!(Health::of(AccountStatus::Ready, Some(50)), Health::Ok);
    /// assert_eq!(Health::of(AccountStatus::Ready, Some(5)), Health::Critical);
    /// assert_eq!(Health::of(AccountStatus::Expired, Some(50)), Health::Blocked);
    /// ```
    #[must_use]
    pub const fn of(status: AccountStatus, worst_remaining: Option<u8>) -> Self {
        if !matches!(status, AccountStatus::Ready | AccountStatus::Imported) {
            return Self::Blocked;
        }
        match worst_remaining {
            Some(0) => Self::Exhausted,
            Some(remaining) if remaining <= 10 => Self::Critical,
            Some(remaining) if remaining <= 25 => Self::Warning,
            Some(_) => Self::Ok,
            None => Self::Unknown,
        }
    }
}

/// Freshness metadata for usage observations.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Freshness {
    /// Unix seconds of the newest observation, when known.
    pub observed_at: Option<i64>,
    /// True when a refresh is known to be in flight.
    pub pending_refresh: bool,
}

impl Freshness {
    /// Builds freshness from an observation time.
    #[must_use]
    pub const fn observed(observed_at: Option<i64>) -> Self {
        Self {
            observed_at,
            pending_refresh: false,
        }
    }
}

/// One usage window in robot form.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotWindow {
    /// Original provider label.
    pub label: String,
    /// Expanded display title.
    pub title: String,
    /// Optional model-group heading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Remaining percent when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<u8>,
    /// Used percent when remaining is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<u8>,
    /// Absolute reset time when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    /// Seconds until reset when the reset is still in the future.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_in_seconds: Option<i64>,
    /// Human reset description.
    pub reset_description: String,
    /// Thirds-based level for remaining quota.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<QuotaLevelRobot>,
}

/// Serializes [`QuotaLevel`] for robot output.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaLevelRobot {
    /// More than two thirds remaining.
    Good,
    /// Between one and two thirds remaining.
    Low,
    /// One third or less remaining.
    Critical,
}

impl From<QuotaLevel> for QuotaLevelRobot {
    fn from(value: QuotaLevel) -> Self {
        match value {
            QuotaLevel::Good => Self::Good,
            QuotaLevel::Low => Self::Low,
            QuotaLevel::Critical => Self::Critical,
        }
    }
}

/// Compact per-account usage row for agents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotAccountUsage {
    /// Provider slug.
    pub provider: String,
    /// Stable account id.
    pub account_id: String,
    /// Display label.
    pub account: String,
    /// Account source.
    pub source: AccountSource,
    /// Account status.
    pub status: AccountStatus,
    /// Health grade.
    pub health: Health,
    /// Worst used percent across windows when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worst_used_percent: Option<f64>,
    /// Usage windows.
    pub windows: Vec<RobotWindow>,
    /// Observation freshness.
    pub freshness: Freshness,
    /// Optional note from the last reading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Last account error when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Provider capability row.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotProvider {
    /// Provider slug.
    pub slug: String,
    /// Display name.
    pub name: String,
    /// Short description.
    pub description: String,
    /// Whether local import is supported.
    pub can_read_local: bool,
    /// Whether a connection flow is supported.
    pub can_connect: bool,
}

/// Top-level robot envelope.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotEnvelope<T> {
    /// Schema version.
    pub schema_version: &'static str,
    /// Generation time (RFC3339).
    pub generated_at: String,
    /// Command or tool name.
    pub command: String,
    /// Successful payload rows.
    pub data: T,
    /// Non-fatal or accompanying errors.
    pub errors: Vec<RobotError>,
    /// Envelope metadata.
    pub meta: RobotMeta,
}

/// Robot error entry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotError {
    /// Stable error code.
    pub error_code: String,
    /// Human message without secrets.
    pub message: String,
    /// Optional recovery suggestions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<String>,
}

/// Envelope metadata.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotMeta {
    /// Output format label.
    pub format: String,
    /// Runtime that produced the envelope.
    pub runtime: Runtime,
}

impl RobotEnvelope<serde_json::Value> {
    /// Builds an envelope around arbitrary JSON data.
    #[must_use]
    pub fn new(
        command: impl Into<String>,
        data: serde_json::Value,
        errors: Vec<RobotError>,
        runtime: Runtime,
        format: impl Into<String>,
        generated_at: impl Into<String>,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            generated_at: generated_at.into(),
            command: command.into(),
            data,
            errors,
            meta: RobotMeta {
                format: format.into(),
                runtime,
            },
        }
    }
}

/// Converts a stored window into robot form.
#[must_use]
pub fn robot_window(provider: Provider, window: &UsageWindow, now_unix: i64) -> RobotWindow {
    let named = window_name(provider, &window.label);
    let remaining = window.remaining_percent;
    let used = remaining.map(|value| 100u8.saturating_sub(value));
    let resets_in_seconds = window
        .resets_at
        .filter(|reset| *reset > now_unix)
        .map(|reset| reset - now_unix);
    RobotWindow {
        label: window.label.clone(),
        title: named.name,
        group: named.group.map(str::to_owned),
        remaining_percent: remaining,
        used_percent: used,
        resets_at: window.resets_at,
        resets_in_seconds,
        reset_description: reset_description(window, now_unix),
        level: remaining.map(|value| QuotaLevel::of(value).into()),
    }
}

/// Builds a compact account usage row from an account and optional reading.
#[must_use]
pub fn robot_account_usage(
    account: &Account,
    reading: Option<&Reading>,
    now_unix: i64,
) -> RobotAccountUsage {
    let windows: Vec<RobotWindow> = reading.map_or_default(|reading| {
        reading
            .windows
            .iter()
            .map(|window| robot_window(account.provider, window, now_unix))
            .collect()
    });
    let worst_remaining = windows
        .iter()
        .filter_map(|window| window.remaining_percent)
        .min();
    let worst_used_percent =
        worst_remaining.map(|remaining| f64::from(100u8.saturating_sub(remaining)));
    RobotAccountUsage {
        provider: account.provider.slug().to_owned(),
        account_id: account.id.clone(),
        account: account_label(account).to_owned(),
        source: account.source,
        status: account.status,
        health: Health::of(account.status, worst_remaining),
        worst_used_percent,
        windows,
        freshness: Freshness::observed(reading.map(|reading| reading.observed_at)),
        note: reading.and_then(|reading| reading.note.clone()),
        error: account.error.clone(),
    }
}

/// Lists every provider as a robot capability row.
#[must_use]
pub fn robot_providers() -> Vec<RobotProvider> {
    Provider::ALL
        .into_iter()
        .map(|provider| RobotProvider {
            slug: provider.slug().to_owned(),
            name: crate::display::provider_name(provider).to_owned(),
            description: crate::display::provider_description(provider).to_owned(),
            can_read_local: provider.can_read_local(),
            can_connect: provider.can_connect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_grades_remaining_percent() {
        assert_eq!(Health::of(AccountStatus::Ready, Some(100)), Health::Ok);
        assert_eq!(Health::of(AccountStatus::Ready, Some(20)), Health::Warning);
        assert_eq!(Health::of(AccountStatus::Ready, Some(5)), Health::Critical);
        assert_eq!(Health::of(AccountStatus::Ready, Some(0)), Health::Exhausted);
        assert_eq!(
            Health::of(AccountStatus::Expired, Some(50)),
            Health::Blocked
        );
    }
}
