//! The weekly Dependabot check across every active GitHub repository of the
//! owner and their organisations (Dossier included), through the signed-in
//! `gh` CLI. Open Dependabot pull requests and security alerts are stored per
//! run; the findings of repositories registered in Dossier go to one
//! long-lived "Dependabot" agent thread per repository, the rest are only
//! reported in Settings → Dependabot.
//!
//! Layout: `parse` (pure: gh output → PRs, alerts, repositories), `plan`
//! (pure: due dates, repository matching, resend fingerprints, the summary
//! line), `message` (pure: the agent prompt), `collect` (gh calls), `store`
//! (migration `agents_013_dependabot`), `engine` (one run at a time, delivery
//! through `agents::inbox`, notification) and `commands`.
//!
//! Schedule: due when the last successful run is 7 days old (the first run
//! comes on the first online check after launch, about 2 minutes in). The
//! loop uses `core::net`, so a run the network interrupted is
//! retried once it is back.

pub mod collect;
pub mod commands;
pub mod engine;
pub mod message;
pub mod model;
pub mod parse;
pub mod plan;
pub mod schema;
pub mod store;

pub use engine::start;
