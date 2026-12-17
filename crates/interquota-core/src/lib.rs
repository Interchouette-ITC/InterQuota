//! Shared account model, provider readers, and persistence for `InterQuota`.

#![forbid(unsafe_code)]

pub mod adapters;
pub mod connection;
pub mod display;
pub mod model;
pub mod paths;
pub mod ports;
pub mod providers;
pub mod query;
pub mod robot;
pub mod service;
pub mod store;

pub use model::{Account, AccountSource, AccountStatus, Provider, Reading, UsageWindow};
