//! What the engine is told about its own rules, and the one way to have a request carried
//! out. It reads the policy file and says for each request what that file, and what is
//! running, allow.
//!
//! Everything here can only take away: a file that cannot be read or has any mistake in it, a
//! repository that is not listed, a value that is not known and the local stop all end in a
//! denied request.
//!
//! Nothing here starts a program or connects anywhere; what does is handed in.
pub mod clock;
pub mod fingerprint;
pub mod local_stop;
pub mod policy;
pub mod policy_file;
pub mod request_log;
pub mod trusted_file;
