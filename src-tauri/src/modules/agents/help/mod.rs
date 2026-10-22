//! Help requests: when the sandbox blocks an agent (pushing, previews, PRs,
//! GitHub reads, sign-ins, service settings), it calls the `request_help`
//! tool of Dossier's MCP server instead of looking for workarounds. Dossier
//! records the request, asks the owner (or approves it on its own for the
//! actions the owner allowed in Settings), carries it out with the owner's
//! credentials through the existing helpers, and resumes the thread with
//! the outcome. The sandbox itself is never loosened and no credential
//! reaches the agent.
//!
//! Layout: `model`, `schema` (migration `agents_016_help_requests`),
//! `validate` (pure: tool arguments, the GitHub path allowlist), `policy`
//! (pure: auto-approve, limits, duplicates), `message` (pure: replies and
//! follow-ups), `mcp` (pure JSON-RPC routing) and `mcp_http` (the
//! `/mcp/<run token>` endpoint), `store`, `exec` (running actions),
//! `engine` (lifecycle, delivery, retry loop) and `commands`.

pub mod commands;
pub mod engine;
pub mod exec;
pub mod mcp;
pub mod mcp_http;
pub mod message;
pub mod model;
pub mod policy;
pub mod schema;
pub mod store;
pub mod validate;

pub use engine::start;
