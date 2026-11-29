//! Fixtures are `gh api graphql` answers for `parse::QUERY`, shaped like a
//! real public PR's (ids kept, names and text made up).

use super::*;

const FIRST: &str = include_str!("fixtures/first_read.json");
const SECOND: &str = include_str!("fixtures/second_read.json");

#[test]
fn snapshot_parses_state_reviews_and_comments() {
    let s = parse_snapshot(SECOND).unwrap();
    assert_eq!((s.state.as_str(), s.mergeable.as_str(), s.review_decision.as_deref()), ("OPEN", "CONFLICTING", Some("CHANGES_REQUESTED")));
    assert_eq!((s.base_ref.as_str(), s.head_oid.len(), s.cross_repo), ("main", 40, false));
    assert_eq!((s.reviews.len(), s.comments.len(), s.inline.len()), (4, 4, 4));
    assert!(s.comments[0].author.bot, "__typename Bot");
    assert!(s.comments[2].author.bot, "a [bot] login");
    assert_eq!(s.comments[3].author.login, "ghost", "a deleted account");
    assert!(s.inline[0].resolved && !s.inline[2].resolved);
    assert_eq!((s.inline[2].path.as_deref(), s.inline[2].line), (Some("src/auth.ts"), None));
    assert!(!s.inline[2].pending && s.inline[3].pending, "a draft review's comment");
}

#[test]
fn graphql_errors_and_missing_prs_are_errors() {
    assert!(parse_snapshot(r#"{"errors":[{"message":"Could not resolve to a PullRequest with the number of 9."}]}"#).unwrap_err().to_string().contains("Could not resolve"));
    assert!(parse_snapshot(r#"{"data":{"repository":{"pullRequest":null}}}"#).is_err());
    assert!(parse_snapshot("not json").is_err());
}

#[test]
fn first_read_only_sets_the_cursor() {
    let s = parse_snapshot(FIRST).unwrap();
    match plan(None, 9, "main", &s) {
        Plan::Baseline(c) => assert_eq!(c, Cursor { review_id: 2023457056, comment_id: 2080158371, inline_id: 1583153997, conflict: false, ..Default::default() }),
        other => panic!("{other:?}"),
    }
}

#[test]
fn new_feedback_and_a_conflict_wake_once() {
    let base = baseline(&parse_snapshot(FIRST).unwrap());
    let second = parse_snapshot(SECOND).unwrap();
    let (wake, next) = since(&base, &second);
    assert_eq!(wake.reviews.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2028628010], "pending and empty reviews are skipped");
    assert_eq!(wake.comments.iter().map(|c| c.id).collect::<Vec<_>>(), vec![2082274688], "bots and empty comments are skipped");
    assert_eq!(wake.inline.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1583234287], "resolved threads and drafts are skipped");
    assert!(wake.conflict);
    let expected = Cursor {
        review_id: 2028800000,
        comment_id: 2082400000,
        inline_id: 1583300000,
        conflict: true,
        pending_reviews: vec![2028700000],
        pending_inline: vec![1583300000],
    };
    assert_eq!(next, expected, "skipped items still move the cursor; drafts are remembered");

    let Plan::Deliver { text, next: stored } = plan(Some(&base), 9, "main", &second) else { panic!("expected a delivery") };
    assert_eq!(stored, next);
    assert!(text.contains("merge conflicts with `main`") && text.contains("origin/main"));
    assert!(text.contains("@bob (requested changes)") && text.contains("on src/auth.ts:") && text.contains("@alice on the conversation"));
    assert_eq!(text.matches("GITHUB REVIEW>>>").count(), 1, "a review body cannot close the fence");
    assert!(text.contains("Do not push") && !text.contains("git push"));

    assert_eq!(plan(Some(&next), 9, "main", &second), Plan::Quiet(None), "the same read again delivers nothing");
}

#[test]
fn conflict_reports_once_until_it_clears() {
    let mut s = parse_snapshot(FIRST).unwrap();
    let mut cur = baseline(&s);
    s.mergeable = "CONFLICTING".into();
    let (w, next) = since(&cur, &s);
    assert!(w.conflict && w.reviews.is_empty());
    cur = next;
    s.mergeable = "UNKNOWN".into();
    let (w, next) = since(&cur, &s);
    assert!(!w.conflict && next.conflict, "unknown keeps the reported conflict");
    s.mergeable = "MERGEABLE".into();
    let (w, next) = since(&next, &s);
    assert!(w.is_empty() && !next.conflict, "resolved");
    s.mergeable = "CONFLICTING".into();
    assert!(since(&next, &s).0.conflict, "a new conflict is reported again");
}

#[test]
fn a_deferred_delivery_keeps_the_cursor() {
    let next = Cursor { review_id: 1, ..Default::default() };
    assert_eq!(cursor_after(&Delivery::Deferred("paused".into()), next.clone()), None);
    let db = crate::modules::test_db();
    let thread = db
        .with(|c| {
            crate::modules::agents::testkit::repo_and_thread(c)?;
            crate::modules::agents::store::get_thread(c, "t1")
        })
        .unwrap();
    assert_eq!(cursor_after(&Delivery::Sent(thread), next.clone()), Some(next));
}

#[test]
fn inputs_need_an_open_pr_and_read_the_switch() {
    let db = crate::modules::test_db();
    db.with(|c| {
        crate::modules::agents::testkit::repo_and_thread(c)?;
        assert!(inputs(c, "t1", 4)?.is_none(), "no PR");
        merge_store::set_pr(c, "t1", 4, "https://github.com/o/r/pull/4")?;
        let i = inputs(c, "t1", 4)?.unwrap();
        assert!(i.watch && !i.auto_merge && i.cursor.is_none());
        assert!(inputs(c, "t1", 5)?.is_none(), "another PR number");
        github_store::set_pr_watch(c, 1, false)?;
        github_store::set_auto_merge(c, "t1", true)?;
        let i = inputs(c, "t1", 4)?.unwrap();
        assert!(!i.watch && i.auto_merge);
        merge_store::set_pr_state(c, "t1", "closed")?;
        assert!(inputs(c, "t1", 4)?.is_none());
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_draft_review_is_delivered_once_submitted() {
    let mut s = parse_snapshot(SECOND).unwrap();
    let (_, cur) = since(&baseline(&parse_snapshot(FIRST).unwrap()), &s);
    assert_eq!(plan(Some(&cur), 9, "main", &s), Plan::Quiet(None), "a draft alone wakes nothing");
    // Bob submits the draft: same ids, no longer pending, both already below the cursor.
    let review = s.reviews.iter_mut().find(|r| r.id == 2028700000).unwrap();
    review.state = "COMMENTED".into();
    let note = s.inline.iter_mut().find(|c| c.id == 1583300000).unwrap();
    note.pending = false;
    let (wake, next) = since(&cur, &s);
    assert_eq!(wake.reviews.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2028700000]);
    assert_eq!(wake.inline.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1583300000]);
    assert!(!wake.conflict, "the conflict was already reported");
    assert!(next.pending_reviews.is_empty() && next.pending_inline.is_empty());
    assert!(since(&next, &s).0.is_empty(), "and only once");
}
