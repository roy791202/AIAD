//! Outermost layer: the only place that touches files, GitHub, Telegram, clock.
//! Concrete adapters are added by later tasks.

pub mod github;
pub mod telegram;
