//! What the engine is told about its own rules, and the one way to have a request carried
//! out. It reads the policy file and says for each request what that file, and what is
//! running, allow.
//!
//! Everything here can only take away: a file that cannot be read or has any mistake in it, a
//! repository that is not listed, a value that is not known and the local stop all end in a
//! denied request.
//!
//! `assembly` puts it all together, and only from what is real. Only `gh_runner` starts a
//! program.
#![deny(unsafe_code)]
pub mod alone;
pub mod assembly;
pub mod clock;
pub mod comparison;
pub mod creation;
pub mod enablement;
pub mod fingerprint;
pub mod gh_runner;
pub mod local_stop;
pub mod notice;
mod own_file;
pub mod policy;
pub mod policy_file;
pub mod record_files;
pub mod record_index;
pub mod request_log;
pub mod settlement;
pub mod trusted_file;
