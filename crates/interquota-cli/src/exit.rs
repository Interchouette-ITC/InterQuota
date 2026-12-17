//! Process exit codes for the `InterQuota` CLI.
//!
//! Stable numeric codes: `0` success, `1` general, `2` missing tool, `3`
//! config/args, `4` timeout. Robot JSON failures still emit an envelope; the
//! process exit code carries the severity.

use std::process::ExitCode;

/// Maps runtime outcomes to process exit codes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Code {
    /// Command succeeded (`0`).
    Success = 0,
    /// General runtime failure or doctor attention required (`1`).
    General = 1,
    /// Required tooling or binary is missing (`2`).
    MissingTool = 2,
    /// Argument or configuration error (`3`).
    Config = 3,
    /// Operation timed out (`4`).
    Timeout = 4,
}

impl From<Code> for ExitCode {
    fn from(value: Code) -> Self {
        Self::from(value as u8)
    }
}
