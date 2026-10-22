//! Local previews: a thread's dev server run from its worktree, outside the
//! agent sandbox, for repositories that are not on Vercel yet. One at a time.
//!
//! Layout: `detect` (pure: package manager, `dev`/`start` script, argv),
//! `proc` (process group spawn/kill, output lines, port checks), `runner`
//! (the single slot, install → start → ready, events) and `commands`.

pub mod commands;
pub mod detect;
pub mod proc;
pub mod runner;

pub use runner::{shutdown, stop_for_thread};
