//! The real platform, reached only through the seams. `status` only reads; `merge` is the
//! one designated merge executor; `text` judges what comes in and goes out.
pub mod merge;
pub mod status;
mod text;
