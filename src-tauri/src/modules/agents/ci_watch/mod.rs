//! The CI failures watch: failed GitHub Actions runs on a registered
//! repository's default branch or on a Dependabot branch go to one
//! long-lived "CI" agent thread per repository, through the signed-in `gh`
//! CLI. Runs on agent threads' own branches are left to the merge loop
//! (`agents::ci`), which hands those back to their thread.
//!
//! Layout: `plan` (pure: which failures are new, the summary line),
//! `message` (pure: the agent prompt), `store` (migration `agents_014_ci_watch`),
//! `repo_check` (one repository: baseline, logs, delivery through
//! `agents::inbox`), `engine` (the loop, one check at a time,
//! notification) and `commands`. Runs and failed logs come from `agents::ci`.
//!
//! Schedule: every 15 minutes through `core::net::run_every`, so
//! it waits while offline and runs again as soon as the network is back.
//! Off when the `agents.ciWatch.enabled` setting is `false`.

pub mod commands;
pub mod engine;
pub mod message;
pub mod model;
pub mod plan;
pub mod repo_check;
pub mod schema;
pub mod store;

pub use engine::start;
