//! Shared account model, provider readers, and persistence for `InterQuota`.

#![forbid(unsafe_code)]

pub mod adapters;
pub mod connection;
pub mod model;
pub mod ports;
pub mod providers;
pub mod service;
pub mod store;

pub use model::{Account, AccountSource, AccountStatus, Provider, Reading, UsageWindow};
