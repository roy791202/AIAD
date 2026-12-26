//! What the engine is told about its own rules. It reads the policy file and says for each
//! request what that file, and what is running, allow.
//!
//! Everything here can only take away: a file that cannot be read or has any mistake in it, a
//! repository that is not listed and the local stop all end in a denied request.
//!
//! Nothing here starts a program or connects anywhere; what does is handed in.
pub mod local_stop;
pub mod policy;
pub mod policy_file;
pub mod trusted_file;
