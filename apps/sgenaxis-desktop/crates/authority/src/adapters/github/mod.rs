//! The real platform, reached only through the seams. `status` only reads; `merge` is the
//! one designated merge executor; `token` looks at the credential before anything is done with
//! it. `identity` finds out whether the Owner approved a grant, and `certification` whose
//! credential the engine has. `cmd` lists the only commands there are; `content`, `pull` and
//! `text` judge what comes in and goes out.
pub mod certification;
pub mod cmd;
pub mod content;
pub mod identity;
pub mod merge;
mod pull;
mod read;
pub mod status;
mod text;
pub mod token;
