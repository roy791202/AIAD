//! Outermost layer. No adapter reaches a real remote. They do not use one another; what
//! they share is in `seam`.
pub mod audit_file;
pub mod certification_fake;
pub mod clock_fixed;
pub mod command_fake;
pub mod github;
pub mod http_fake;
pub mod idempotency_file;
pub mod idempotency_mem;
pub mod identity_mock;
pub mod merge_fake;
pub mod platform_fake;
pub mod policy_fake;
pub mod publish_fake;
pub mod registry;
pub mod registry_mem;
pub mod seam;
pub mod secret_fake;
pub mod secrets;
