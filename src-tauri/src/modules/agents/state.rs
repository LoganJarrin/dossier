//! Run state machine: queued → starting → working ⇄ needs_you → done | failed | cancelled.
//! A run stopped by a Claude usage limit goes to `paused_limit` (not a failure)
//! and returns to `queued` when it resumes on the same session.

use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// Every run starts here.
    #[default]
    Queued,
    Starting,
    Working,
    NeedsYou,
    Done,
    Failed,
    Cancelled,
    PausedLimit,
}

impl RunState {
    pub fn as_str(self) -> &'static str {
        match self {
            RunState::Queued => "queued",
            RunState::Starting => "starting",
            RunState::Working => "working",
            RunState::NeedsYou => "needs_you",
            RunState::Done => "done",
            RunState::Failed => "failed",
            RunState::Cancelled => "cancelled",
            RunState::PausedLimit => "paused_limit",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, RunState::Done | RunState::Failed | RunState::Cancelled)
    }

    /// Live states hold a child process (or will shortly).
    pub fn is_live(self) -> bool {
        matches!(self, RunState::Starting | RunState::Working | RunState::NeedsYou)
    }

    /// Not finished: the run holds its thread now (live) or will later
    /// (queued, paused by a usage limit or a restart).
    #[cfg(test)]
    pub fn is_active(self) -> bool {
        !self.is_terminal()
    }

    /// Active but not started: waiting in the queue or paused, so a message
    /// for the thread can still join it.
    #[cfg(test)]
    pub fn is_pending(self) -> bool {
        self.is_active() && !self.is_live()
    }

    pub fn can_go(self, next: RunState) -> bool {
        use RunState::*;
        match (self, next) {
            (Queued, Starting) | (Queued, Cancelled) | (Queued, Failed) => true,
            (Starting, Working) | (Starting, Failed) | (Starting, Cancelled) => true,
            (Working, NeedsYou) | (Working, Done) | (Working, Failed) | (Working, Cancelled) => true,
            (NeedsYou, Working) | (NeedsYou, Failed) | (NeedsYou, Cancelled) | (NeedsYou, Done) => true,
            (Starting, PausedLimit) | (Working, PausedLimit) | (NeedsYou, PausedLimit) => true,
            (PausedLimit, Queued) | (PausedLimit, Cancelled) => true,
            _ => false,
        }
    }
}

impl fmt::Display for RunState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RunState {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        Ok(match s {
            "queued" => RunState::Queued,
            "starting" => RunState::Starting,
            "working" => RunState::Working,
            "needs_you" => RunState::NeedsYou,
            "done" => RunState::Done,
            "failed" => RunState::Failed,
            "cancelled" => RunState::Cancelled,
            "paused_limit" => RunState::PausedLimit,
            _ => return Err(()),
        })
    }
}

impl rusqlite::types::FromSql for RunState {
    fn column_result(v: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        v.as_str()?.parse().map_err(|()| rusqlite::types::FromSqlError::InvalidType)
    }
}

/// A thread's state: its latest run's state, or `idle` before its first run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ThreadState {
    Idle,
    Queued,
    Starting,
    Working,
    NeedsYou,
    Done,
    Failed,
    Cancelled,
    PausedLimit,
}

impl ThreadState {
    pub fn run(self) -> Option<RunState> {
        Some(match self {
            ThreadState::Idle => return None,
            ThreadState::Queued => RunState::Queued,
            ThreadState::Starting => RunState::Starting,
            ThreadState::Working => RunState::Working,
            ThreadState::NeedsYou => RunState::NeedsYou,
            ThreadState::Done => RunState::Done,
            ThreadState::Failed => RunState::Failed,
            ThreadState::Cancelled => RunState::Cancelled,
            ThreadState::PausedLimit => RunState::PausedLimit,
        })
    }
}

impl From<RunState> for ThreadState {
    fn from(r: RunState) -> Self {
        match r {
            RunState::Queued => ThreadState::Queued,
            RunState::Starting => ThreadState::Starting,
            RunState::Working => ThreadState::Working,
            RunState::NeedsYou => ThreadState::NeedsYou,
            RunState::Done => ThreadState::Done,
            RunState::Failed => ThreadState::Failed,
            RunState::Cancelled => ThreadState::Cancelled,
            RunState::PausedLimit => ThreadState::PausedLimit,
        }
    }
}

impl fmt::Display for ThreadState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.run().map_or("idle", RunState::as_str))
    }
}

impl rusqlite::types::FromSql for ThreadState {
    fn column_result(v: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match v.as_str()? {
            "idle" => Ok(ThreadState::Idle),
            s => s.parse::<RunState>().map(Into::into).map_err(|()| rusqlite::types::FromSqlError::InvalidType),
        }
    }
}

/// Every state, for checks that must cover them all.
#[cfg(test)]
pub const ALL: [RunState; 8] = [
    RunState::Queued,
    RunState::Starting,
    RunState::Working,
    RunState::NeedsYou,
    RunState::Done,
    RunState::Failed,
    RunState::Cancelled,
    RunState::PausedLimit,
];

/// `state IN (…)` list of the active states, so SQL agrees with `is_active`.
pub const ACTIVE_SQL: &str = "'queued','starting','working','needs_you','paused_limit'";
/// `state IN (…)` list of the live states, so SQL agrees with `is_live`.
pub const LIVE_SQL: &str = "'starting','working','needs_you'";
/// `state IN (…)` list of the pending states, so SQL agrees with `is_pending`.
pub const PENDING_SQL: &str = "'queued','paused_limit'";
/// `state IN (…)` list of the finished states, so SQL agrees with `is_terminal`.
pub const TERMINAL_SQL: &str = "'done','failed','cancelled'";

/// Permission modes accepted by `claude -p --permission-mode`.
/// `auto` is Claude Code's own auto mode: safe actions run without asking and
/// risky ones still come to Dossier as permission prompts (never bypassPermissions).
pub const PERMISSION_MODES: &[&str] = &["auto", "manual", "acceptEdits", "plan"];
pub const DEFAULT_PERMISSION_MODE: &str = "auto";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path() {
        let path = [RunState::Queued, RunState::Starting, RunState::Working, RunState::NeedsYou, RunState::Working, RunState::Done];
        for w in path.windows(2) {
            assert!(w[0].can_go(w[1]), "{} -> {}", w[0], w[1]);
        }
    }

    #[test]
    fn terminal_states_are_final() {
        for t in [RunState::Done, RunState::Failed, RunState::Cancelled] {
            assert!(t.is_terminal());
            assert!(!t.can_go(RunState::Working));
            assert!(!t.can_go(RunState::Queued));
        }
        assert!(!RunState::Queued.can_go(RunState::Working));
        assert!(!RunState::Working.can_go(RunState::Starting));
    }

    #[test]
    fn usage_pause_resumes_through_the_queue() {
        let path = [RunState::Queued, RunState::Starting, RunState::Working, RunState::PausedLimit, RunState::Queued, RunState::Starting];
        for w in path.windows(2) {
            assert!(w[0].can_go(w[1]), "{} -> {}", w[0], w[1]);
        }
        assert!(RunState::NeedsYou.can_go(RunState::PausedLimit));
        assert!(RunState::PausedLimit.can_go(RunState::Cancelled));
        assert!(!RunState::PausedLimit.is_terminal() && !RunState::PausedLimit.is_live());
        assert!(!RunState::PausedLimit.can_go(RunState::Working));
        assert!(!RunState::Done.can_go(RunState::PausedLimit));
    }

    #[test]
    fn sql_lists_match_the_enum() {
        let list = |f: fn(RunState) -> bool| ALL.iter().filter(|s| f(**s)).map(|s| format!("'{s}'")).collect::<Vec<_>>().join(",");
        assert_eq!(ACTIVE_SQL, list(RunState::is_active));
        assert_eq!(LIVE_SQL, list(RunState::is_live));
        assert_eq!(TERMINAL_SQL, list(RunState::is_terminal));
        assert_eq!(PENDING_SQL, list(RunState::is_pending));
        assert!(RunState::PausedLimit.is_active() && RunState::Queued.is_active());
    }

    #[test]
    fn round_trips_strings() {
        for s in ["queued", "starting", "working", "needs_you", "done", "failed", "cancelled", "paused_limit"] {
            assert_eq!(s.parse::<RunState>().unwrap().as_str(), s);
        }
        assert!("bogus".parse::<RunState>().is_err());
    }
}
