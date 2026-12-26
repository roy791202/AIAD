//! The real platform, reached only through the seams. `status` only reads; `merge` is the
//! one designated merge executor; `pull` and `text`
//! judge what comes in and goes out.
pub mod merge;
mod pull;
pub mod status;
mod text;
