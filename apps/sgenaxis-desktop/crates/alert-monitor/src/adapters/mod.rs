//! Outermost layer: the only place that touches files, GitHub, Telegram, clock.
//! Concrete adapters are added by later tasks.

pub mod baseline;
mod board_restore;
pub mod boardjson;
pub mod branch_results;
pub mod clock;
pub mod config;
pub mod git_branches;
pub mod git_guard;
pub mod github;
pub mod github_prs;
pub mod instance_lock;
pub mod marks;
pub mod observe;
mod process_tree;
pub mod runner;
pub mod schedule;
mod stale_read;
pub mod state;
pub mod telegram;
pub mod telegram_send;
pub mod tick_scheduled;
