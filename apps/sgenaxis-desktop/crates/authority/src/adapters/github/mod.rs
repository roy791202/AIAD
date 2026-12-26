//! The real platform, reached only through the seams. `status` only reads; `merge` is the
//! one designated merge executor; `token` looks at the credential before anything is done with
//! it. `cmd` lists the only commands there are; `pull` and `text` judge what comes in and
//! goes out.
pub mod cmd;
pub mod merge;
mod pull;
pub mod status;
mod text;
pub mod token;
