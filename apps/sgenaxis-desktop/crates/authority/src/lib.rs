//! Delegated Authority engine shell (PD-DA-SHELL-01). It enables no real capability.
//!
//! Dependency direction (outer → inner): `adapters` → `app` → `ports`/`core`.
//! `core` is pure; `ports` only declare contracts. Enforced by `tests/layering.rs`;
//! `tests/structural.rs` keeps ways around the platform rules out of the surface.
#![forbid(unsafe_code)]

pub mod adapters;
pub mod app;
pub mod core;
pub mod ports;
