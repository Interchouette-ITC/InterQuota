//! Process exit codes for the `InterQuota` CLI.

use std::process::ExitCode;

/// Maps runtime outcomes to process exit codes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Code {
    /// Command succeeded.
    Success = 0,
    /// General runtime failure or doctor attention required.
    General = 1,
    /// Required tooling or binary is missing.
    MissingTool = 2,
    /// Argument or configuration error.
    Config = 3,
    /// Operation timed out.
    Timeout = 4,
}

impl From<Code> for ExitCode {
    fn from(value: Code) -> Self {
        Self::from(value as u8)
    }
}
