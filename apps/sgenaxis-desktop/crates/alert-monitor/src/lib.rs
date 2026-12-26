//! ALERT / Pipeline Monitor shell (PD-ALERT-SHELL-01).
//!
//! Dependency direction (outer → inner): `adapters` → `app` → `ports`/`core`.
//! `core` is pure; `ports` only declare contracts. Enforced by `tests/layering.rs`.
// `deny`, not `forbid`: the one Windows job-object module in `adapters` opts in.
#![deny(unsafe_code)]

pub mod adapters;
pub mod app;
pub mod core;
pub mod ports;
