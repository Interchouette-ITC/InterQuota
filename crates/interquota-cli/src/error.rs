//! CLI errors with stable codes and recovery suggestions.
//!
//! Human mode prints `message` plus each suggestion on stderr. JSON/Markdown
//! mode wraps the same fields in a robot envelope via [`crate::output::print_error`].

use crate::exit::Code;

/// A CLI failure that can be rendered for humans or JSON.
#[derive(Debug)]
pub struct CliError {
    /// Stable machine-readable code (for example `unknown_provider`).
    pub error_code: String,
    /// Human message without secrets.
    pub message: String,
    /// Suggested next commands or actions.
    pub suggestions: Vec<String>,
    /// Process exit code.
    pub exit: Code,
}

impl CliError {
    /// Builds a configuration or parse error.
    #[must_use]
    pub fn config(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            error_code: code.into(),
            message: message.into(),
            suggestions: Vec::new(),
            exit: Code::Config,
        }
    }

    /// Builds a general runtime error.
    #[must_use]
    pub fn general(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            error_code: code.into(),
            message: message.into(),
            suggestions: Vec::new(),
            exit: Code::General,
        }
    }

    /// Builds a timeout error.
    #[must_use]
    pub fn timeout(message: impl Into<String>) -> Self {
        Self {
            error_code: "timeout".to_owned(),
            message: message.into(),
            suggestions: vec!["Retry the command.".to_owned()],
            exit: Code::Timeout,
        }
    }

    /// Adds a recovery suggestion.
    #[must_use]
    pub fn suggest(mut self, suggestion: impl Into<String>) -> Self {
        self.suggestions.push(suggestion.into());
        self
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CliError {}
