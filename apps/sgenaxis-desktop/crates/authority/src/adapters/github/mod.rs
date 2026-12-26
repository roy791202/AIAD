//! The real platform, reached only through the seams. `status` only reads; `merge` is the
//! one designated merge executor.
pub mod merge;
pub mod status;
