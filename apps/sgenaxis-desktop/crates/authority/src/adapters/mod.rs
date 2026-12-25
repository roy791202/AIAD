//! Outermost layer. Fakes only, added by later tasks; no adapter reaches a real remote.
pub mod audit_file;
pub mod certification_fake;
pub mod clock_fixed;
pub mod idempotency_mem;
pub mod identity_mock;
pub mod merge_fake;
pub mod platform_fake;
pub mod policy_fake;
pub mod publish_fake;
pub mod registry_mem;
