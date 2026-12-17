//! Shared account model, provider readers, and persistence for `InterQuota`.
//!
//! CLI, MCP, and the desktop UI all call into this crate. Robot JSON shapes live
//! in [`robot`] and stay aligned with `schemas/interquota-v1.schema.json`.

#![forbid(unsafe_code)]

/// OS adapters for files, HTTP, secrets, and clocks.
pub mod adapters;
/// Connect flows and credential exchange.
pub mod connection;
/// Human-facing labels and quota presentation helpers.
pub mod display;
/// Providers, accounts, readings, and remaining-percent helpers.
pub mod model;
/// Data-directory and database path resolution.
pub mod paths;
/// Ports that provider readers and services depend on.
pub mod ports;
/// Local provider readers.
pub mod providers;
/// Query helpers over stored accounts and readings.
pub mod query;
/// Versioned robot DTOs for CLI JSON and MCP structured content.
pub mod robot;
/// Import, refresh, and account lifecycle service.
pub mod service;
/// SQLite persistence and the [`store::Repository`] trait.
pub mod store;

pub use model::{Account, AccountSource, AccountStatus, Provider, Reading, UsageWindow};
