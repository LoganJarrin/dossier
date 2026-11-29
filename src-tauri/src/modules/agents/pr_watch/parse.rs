//! Pure parts of the PR watch: gh's GraphQL answer about one pull request,
//! the cursor of what was already seen, what is new since, and the
//! follow-up that hands it to the thread's agent.

use serde::Deserialize;

use crate::core::error::{AppError, AppResult};
use crate::modules::agents::compose::{self, Fence};

/// One read per PR per pass: state for auto-merge and the watch together.
/// `last: 30` bounds the answer; more than 30 new items between two polls
/// (90 s apart) would lose the oldest, which is acceptable.
pub const QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      state isDraft mergeable reviewDecision baseRefName headRefName headRefOid isCrossRepository
      reviews(last: 30) { nodes { databaseId state body url author { __typename login } } }
      comments(last: 30) { nodes { databaseId body url author { __typename login } } }
      reviewThreads(last: 30) { nodes { isResolved comments(last: 10) { nodes { databaseId body path line url author { __typename login } pullRequestReview { databaseId state } } } } }
    }
  }
}";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Author {
    pub login: String,
    pub bot: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Review {
    pub id: i64,
    /// APPROVED, CHANGES_REQUESTED, COMMENTED, DISMISSED or PENDING.
    pub state: String,
    pub body: String,
    pub url: String,
    pub author: Author,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Comment {
    pub id: i64,
    pub body: String,
    pub url: String,
    pub author: Author,
    /// Inline review comments only.
    pub path: Option<String>,
    pub line: Option<i64>,
    pub resolved: bool,
    /// Part of a review its author has not submitted yet.
    pub pending: bool,
}

/// What GitHub says about the PR right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrSnapshot {
    /// OPEN, CLOSED or MERGED.
    pub state: String,
    pub is_draft: bool,
    /// MERGEABLE, CONFLICTING or UNKNOWN (GitHub is still computing).
    pub mergeable: String,
    /// None when the repository requires no review.
    pub review_decision: Option<String>,
    pub base_ref: String,
    pub head_ref: String,
    pub head_oid: String,
    pub cross_repo: bool,
    pub reviews: Vec<Review>,
    /// Conversation comments on the PR.
    pub comments: Vec<Comment>,
    /// Comments on lines of the diff.
    pub inline: Vec<Comment>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAuthor {
    #[serde(rename = "__typename")]
    typename: String,
    login: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawReviewRef {
    state: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawNode {
    database_id: Option<i64>,
    state: String,
    body: String,
    url: String,
    path: Option<String>,
    line: Option<i64>,
    author: Option<RawAuthor>,
    pull_request_review: Option<RawReviewRef>,
}

#[derive(Deserialize, Default)]
struct Nodes<T> {
    #[serde(default)]
    nodes: Vec<Option<T>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawThread {
    is_resolved: bool,
    comments: Nodes<RawNode>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawPr {
    state: String,
    is_draft: bool,
    mergeable: String,
    review_decision: Option<String>,
    base_ref_name: String,
    head_ref_name: String,
    head_ref_oid: String,
    is_cross_repository: bool,
    reviews: Nodes<RawNode>,
    comments: Nodes<RawNode>,
    review_threads: Nodes<RawThread>,
}

fn author(a: Option<RawAuthor>) -> Author {
    match a {
        // A deleted account ("ghost") has no author.
        None => Author { login: "ghost".into(), bot: false },
        Some(a) => Author { bot: a.typename == "Bot" || a.login.ends_with("[bot]"), login: a.login },
    }
}

fn comment(n: RawNode, resolved: bool) -> Option<Comment> {
    let pending = n.pull_request_review.as_ref().is_some_and(|r| r.state == "PENDING");
    Some(Comment { id: n.database_id?, body: n.body, url: n.url, author: author(n.author), path: n.path, line: n.line, resolved, pending })
}

fn unexpected(why: impl std::fmt::Display) -> AppError {
    AppError::External(format!("gh api graphql returned an unexpected answer: {why}"))
}

/// Parse `gh api graphql` output for [`QUERY`].
pub fn parse_snapshot(json: &str) -> AppResult<PrSnapshot> {
    let v: serde_json::Value = serde_json::from_str(json.trim()).map_err(unexpected)?;
    if let Some(msg) = v["errors"][0]["message"].as_str() {
        return Err(AppError::External(format!("GitHub refused the pull request query: {}", crate::core::text::truncate_chars(msg, 300))));
    }
    let pr = &v["data"]["repository"]["pullRequest"];
    if pr.is_null() {
        return Err(unexpected("no pull request"));
    }
    let raw: RawPr = serde_json::from_value(pr.clone()).map_err(unexpected)?;
    let reviews = raw
        .reviews
        .nodes
        .into_iter()
        .flatten()
        .filter_map(|n| Some(Review { id: n.database_id?, state: n.state, body: n.body, url: n.url, author: author(n.author) }))
        .collect();
    let comments = raw.comments.nodes.into_iter().flatten().filter_map(|n| comment(n, false)).collect();
    let inline = raw
        .review_threads
        .nodes
        .into_iter()
        .flatten()
        .flat_map(|t| {
            let resolved = t.is_resolved;
            t.comments.nodes.into_iter().flatten().filter_map(move |n| comment(n, resolved))
        })
        .collect();
    Ok(PrSnapshot {
        state: raw.state,
        is_draft: raw.is_draft,
        mergeable: raw.mergeable,
        review_decision: raw.review_decision.filter(|d| !d.is_empty()),
        base_ref: raw.base_ref_name,
        head_ref: raw.head_ref_name,
        head_oid: raw.head_ref_oid,
        cross_repo: raw.is_cross_repository,
        reviews,
        comments,
        inline,
    })
}

/// The newest ids already seen (each id space separately: reviews, comments
/// and inline comments are numbered independently), whether the conflict
/// was already reported, and the reviews and inline comments that were
/// pending (unsubmitted, which only their author sees) at that read: a
/// review keeps its id when submitted, by when the cursor is past it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cursor {
    pub review_id: i64,
    pub comment_id: i64,
    pub inline_id: i64,
    pub conflict: bool,
    pub pending_reviews: Vec<i64>,
    pub pending_inline: Vec<i64>,
}

/// What is new since the cursor and worth waking the agent for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wake {
    pub reviews: Vec<Review>,
    pub comments: Vec<Comment>,
    pub inline: Vec<Comment>,
    pub conflict: bool,
}

impl Wake {
    pub fn is_empty(&self) -> bool {
        self.reviews.is_empty() && self.comments.is_empty() && self.inline.is_empty() && !self.conflict
    }
}

fn max_id(ids: impl Iterator<Item = i64>, floor: i64) -> i64 {
    ids.fold(floor, i64::max)
}

/// A conflict is reported once: CONFLICTING sets it, MERGEABLE clears it
/// (so a later conflict is reported again) and UNKNOWN leaves it.
fn conflict_now(mergeable: &str, before: bool) -> bool {
    match mergeable {
        "CONFLICTING" => true,
        "MERGEABLE" => false,
        _ => before,
    }
}

/// The cursor for a PR seen for the first time: everything on it counts as
/// seen, so adopting a PR or upgrading never replays its history.
pub fn baseline(s: &PrSnapshot) -> Cursor {
    Cursor {
        review_id: max_id(s.reviews.iter().map(|r| r.id), 0),
        comment_id: max_id(s.comments.iter().map(|c| c.id), 0),
        inline_id: max_id(s.inline.iter().map(|c| c.id), 0),
        conflict: conflict_now(&s.mergeable, false),
        pending_reviews: pending_reviews(s),
        pending_inline: pending_inline(s),
    }
}

fn pending_reviews(s: &PrSnapshot) -> Vec<i64> {
    s.reviews.iter().filter(|r| r.state == "PENDING").map(|r| r.id).collect()
}

fn pending_inline(s: &PrSnapshot) -> Vec<i64> {
    s.inline.iter().filter(|c| c.pending).map(|c| c.id).collect()
}

/// Reviews that ask for something: changes requested always, otherwise a
/// review with a written body. Pending (unsubmitted) and dismissed reviews
/// and bots never count.
fn review_counts(r: &Review) -> bool {
    !r.author.bot
        && match r.state.as_str() {
            "CHANGES_REQUESTED" => true,
            "COMMENTED" | "APPROVED" => !r.body.trim().is_empty(),
            _ => false,
        }
}

fn comment_counts(c: &Comment) -> bool {
    !c.author.bot && !c.resolved && !c.pending && !c.body.trim().is_empty()
}

/// What is new since `cur`, and the cursor to store once it is delivered.
/// Skipped items (bots, resolved threads) still move the cursor; a review
/// or inline comment that was pending at the last read counts as new once
/// it is submitted.
pub fn since(cur: &Cursor, s: &PrSnapshot) -> (Wake, Cursor) {
    let reviews = s
        .reviews
        .iter()
        .filter(|r| (r.id > cur.review_id || cur.pending_reviews.contains(&r.id)) && review_counts(r))
        .cloned()
        .collect();
    let comments = s.comments.iter().filter(|c| c.id > cur.comment_id && comment_counts(c)).cloned().collect();
    let inline = s
        .inline
        .iter()
        .filter(|c| (c.id > cur.inline_id || cur.pending_inline.contains(&c.id)) && comment_counts(c))
        .cloned()
        .collect();
    let conflict = conflict_now(&s.mergeable, cur.conflict);
    let next = Cursor {
        review_id: max_id(s.reviews.iter().map(|r| r.id), cur.review_id),
        comment_id: max_id(s.comments.iter().map(|c| c.id), cur.comment_id),
        inline_id: max_id(s.inline.iter().map(|c| c.id), cur.inline_id),
        conflict,
        pending_reviews: pending_reviews(s),
        pending_inline: pending_inline(s),
    };
    (Wake { reviews, comments, inline, conflict: conflict && !cur.conflict }, next)
}

const REVIEW_FENCE: Fence = Fence::new("GITHUB REVIEW");
const BODY_CHARS: usize = 2_000;

fn review_label(state: &str) -> &'static str {
    match state {
        "CHANGES_REQUESTED" => "requested changes",
        "APPROVED" => "approved with a comment",
        _ => "reviewed",
    }
}

/// The follow-up for what is new on the thread's PR. Review text comes from
/// whoever can comment on the PR, so it is fenced as data and capped.
pub fn wake_prompt(pr_number: i64, base: &str, w: &Wake) -> String {
    let mut parts = Vec::new();
    if w.conflict {
        parts.push(format!(
            "Pull request #{pr_number} now has merge conflicts with `{base}`. Merge `origin/{base}` into this branch (fetch it first if you can), resolve the conflicts, make sure the code still builds and the tests pass, and commit the merge."
        ));
    }
    let mut facts = Vec::new();
    for r in &w.reviews {
        let body = r.body.trim();
        let text = if body.is_empty() { String::new() } else { format!(":\n{}", compose::cap_head(body, BODY_CHARS)) };
        facts.push(format!("Review by @{} ({}){text}\n{}", r.author.login, review_label(&r.state), r.url));
    }
    for c in &w.inline {
        let place = match (&c.path, c.line) {
            (Some(p), Some(l)) => format!(" on {p}:{l}"),
            (Some(p), None) => format!(" on {p}"),
            _ => String::new(),
        };
        facts.push(format!("Comment by @{}{place}:\n{}\n{}", c.author.login, compose::cap_head(c.body.trim(), BODY_CHARS), c.url));
    }
    for c in &w.comments {
        facts.push(format!("Comment by @{} on the conversation:\n{}\n{}", c.author.login, compose::cap_head(c.body.trim(), BODY_CHARS), c.url));
    }
    if !facts.is_empty() {
        let n = w.reviews.len() + w.inline.len() + w.comments.len();
        parts.push(format!(
            "Pull request #{pr_number} got new review feedback ({}). Address what it asks for where it makes sense, and say briefly in your summary what you changed and anything you chose not to change and why.\n\n{}\n\n{}",
            compose::plural(n, "item", "items"),
            REVIEW_FENCE.wrap(&compose::cap_head(&facts.join("\n\n"), compose::MAX_OUTPUT)),
            REVIEW_FENCE.note("GitHub (pull request reviews and comments)", "what reviewers asked for")
        ));
    }
    parts.push("Commit your work when you are done. Do not push; the owner pushes the branch from Dossier.".into());
    parts.join("\n\n")
}
