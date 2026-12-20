//! ALERT / Pipeline Monitor shell (PD-ALERT-SHELL-01).
//!
//! Dependency direction (outer → inner): `adapters` → `app` → `ports`/`core`.
//! `core` is pure; `ports` only declare contracts. Enforced by `tests/layering.rs`.
#![forbid(unsafe_code)]

pub mod adapters;
pub mod app;
pub mod core;
pub mod ports;
