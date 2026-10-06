//! Unit tests for pages, FTS search, tree moves, targets and comments.

use rusqlite::Connection;

use super::comments::{self, Anchor, NewComment};
use super::pages::{self, NewPage, PagePatch};
use super::{search, targets};

fn with_db(f: impl FnOnce(&mut Connection)) {
    let db = crate::modules::test_db();
    db.with(|c| {
        f(c);
        Ok(())
    })
    .unwrap();
}

fn page(c: &Connection, parent: Option<&str>, title: &str) -> String {
    let p = pages::create(
        c,
        NewPage { parent_id: parent.map(Into::into), title: title.into(), ..Default::default() },
    )
    .unwrap();
    p.meta.id
}

/// Content with one paragraph of `text`; search sees the text derived from it.
fn set_text(c: &Connection, id: &str, text: &str) {
    let content = serde_json::to_string(&vec![super::append::paragraph(text)]).unwrap();
    pages::update(c, id, PagePatch { content_json: Some(content), ..Default::default() }).unwrap();
}

#[test]
fn crud_roundtrip() {
    with_db(|c| {
        let id = page(c, None, "First");
        let patch = PagePatch {
            title: Some("Renamed".into()),
            icon: Some("📝".into()),
            content_json: Some(r#"[{"type":"paragraph"}]"#.into()),
            favorite: Some(true),
            base_updated_at: None,
        };
        let meta = pages::update(c, &id, patch).unwrap();
        assert_eq!(meta.title, "Renamed");
        assert_eq!(meta.icon.as_deref(), Some("📝"));
        assert!(meta.favorite);
        let full = pages::get(c, &id).unwrap();
        assert!(full.content_json.contains("paragraph"));

        // Empty icon clears it; other fields untouched.
        let meta = pages::update(c, &id, PagePatch { icon: Some(String::new()), ..Default::default() }).unwrap();
        assert_eq!(meta.icon, None);
        assert_eq!(meta.title, "Renamed");
    });
}

#[test]
fn rejects_bad_content() {
    with_db(|c| {
        let id = page(c, None, "x");
        let not_array = PagePatch { content_json: Some("{}".into()), ..Default::default() };
        assert!(pages::update(c, &id, not_array).is_err());
        let huge = PagePatch {
            content_json: Some(format!("[\"{}\"]", "a".repeat(5 * 1024 * 1024 + 1))),
            ..Default::default()
        };
        assert!(pages::update(c, &id, huge).is_err());
    });
}

#[test]
fn trash_restore_purge() {
    with_db(|c| {
        let a = page(c, None, "A");
        let b = page(c, Some(&a), "B");
        pages::trash(c, &a).unwrap();
        assert!(pages::list_tree(c).unwrap().is_empty());
        let trash = pages::list_trash(c).unwrap();
        assert_eq!(trash.len(), 1, "only the trash root is listed");
        assert!(pages::update(c, &b, PagePatch::default()).is_err());

        pages::restore(c, &a, pages::RestoreMode::WithBatch).unwrap();
        assert_eq!(pages::list_tree(c).unwrap().len(), 2);

        // Restoring a child whose parent is trashed brings it back at the root.
        pages::trash(c, &a).unwrap();
        let restored = pages::restore(c, &b, pages::RestoreMode::WithBatch).unwrap();
        assert_eq!(restored.parent_id, None);

        assert!(pages::purge(c, &b).is_err(), "live pages cannot be purged");
        pages::purge(c, &a).unwrap();
        assert!(pages::get(c, &a).is_err());
        assert_eq!(pages::list_tree(c).unwrap().len(), 1);
    });
}

#[test]
fn moves_reject_cycles() {
    with_db(|c| {
        let a = page(c, None, "A");
        let b = page(c, Some(&a), "B");
        let d = page(c, Some(&b), "D");
        assert!(pages::move_page(c, &a, Some(&d), None).is_err());
        assert!(pages::move_page(c, &a, Some(&a), None).is_err());
        let moved = pages::move_page(c, &d, None, Some(0.5)).unwrap();
        assert_eq!(moved.parent_id, None);
        assert_eq!(moved.position, 0.5);
        let moved = pages::move_page(c, &a, Some(&d), None).unwrap();
        assert_eq!(moved.parent_id.as_deref(), Some(d.as_str()));
        assert!(pages::move_page(c, &d, None, Some(f64::NAN)).is_err());
        assert_eq!(pages::ancestors(c, &b).unwrap(), vec![b.clone(), a.clone(), d.clone()]);
    });
}

#[test]
fn fts_search_and_snippets() {
    with_db(|c| {
        let a = page(c, None, "Rust notes");
        let b = page(c, None, "Groceries");
        set_text(c, &a, "Ownership and borrowing in Rust are the core ideas.");
        set_text(c, &b, "Milk, eggs, café beans");

        let hits = search::search(c, "borrow", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, a);
        assert!(hits[0].snippet.contains("\u{2}borrowing\u{3}"));

        // Diacritics fold; title matches count.
        assert_eq!(search::search(c, "cafe", 10).unwrap()[0].id, b);
        assert_eq!(search::search(c, "groceries", 10).unwrap()[0].id, b);

        // Updates re-index; trashed pages drop out; FTS syntax is neutralised.
        set_text(c, &a, "Lifetimes only now");
        assert!(search::search(c, "borrow", 10).unwrap().is_empty());
        pages::trash(c, &b).unwrap();
        assert!(search::search(c, "cafe", 10).unwrap().is_empty());
        assert!(search::search(c, "\"unbalanced OR NEAR(", 10).is_ok());
        assert!(search::search(c, "  ", 10).unwrap().is_empty());
    });
}

#[test]
fn backlinks_by_title_mention() {
    with_db(|c| {
        let a = page(c, None, "Plan");
        let b = page(c, None, "Diary");
        set_text(c, &b, "See [[Plan]] for details");
        let links = search::backlinks(c, &a).unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].id, b);
    });
}

#[test]
fn a_trashed_journal_returns_without_its_other_pages() {
    with_db(|c| {
        let old = targets::daily(c, "2026-10-01").unwrap();
        let journal = old.meta.parent_id.clone().unwrap();
        pages::trash(c, &journal).unwrap();
        let today = targets::daily(c, "2026-10-08").unwrap();
        assert_eq!(today.meta.parent_id.as_deref(), Some(journal.as_str()));
        assert!(pages::get(c, &journal).unwrap().meta.deleted_at.is_none(), "the Journal page is back");
        assert!(pages::get(c, &old.meta.id).unwrap().meta.deleted_at.is_some(), "the old day stays in the trash");
        let back = targets::daily(c, "2026-10-01").unwrap();
        assert!(back.meta.deleted_at.is_none() && back.meta.parent_id.as_deref() == Some(journal.as_str()));
    });
}

#[test]
fn daily_pages_live_in_the_journal() {
    with_db(|c| {
        let d1 = targets::daily(c, "2026-10-06").unwrap();
        let d2 = targets::daily(c, "2026-10-06").unwrap();
        assert_eq!(d1.meta.id, d2.meta.id);
        let journal = d1.meta.parent_id.clone().unwrap();
        let d3 = targets::daily(c, "2026-10-07").unwrap();
        assert_eq!(d3.meta.parent_id.as_deref(), Some(journal.as_str()));
        assert!(targets::daily(c, "2026-02-30").is_err());
    });
}

fn add(c: &Connection, body: &str, parent: Option<&str>, anchor: Option<Anchor>) -> comments::Comment {
    comments::add(
        c,
        NewComment {
            target_kind: "agents.run".into(),
            target_id: "run-1".into(),
            anchor,
            body: body.into(),
            parent_id: parent.map(Into::into),
        },
    )
    .unwrap()
}

#[test]
fn comment_threads_and_resolve() {
    with_db(|c| {
        let anchor = Anchor { file: Some("src/lib.rs".into()), line: Some(42), quote: None };
        let root = add(c, "Why this?", None, Some(anchor.clone()));
        assert_eq!(root.anchor, Some(anchor));
        let reply = add(c, "Because.", Some(&root.id), None);
        assert_eq!(reply.parent_id.as_deref(), Some(root.id.as_str()));
        // Replying to a reply attaches to the root.
        let nested = add(c, "Ok", Some(&reply.id), None);
        assert_eq!(nested.parent_id.as_deref(), Some(root.id.as_str()));

        let empty_anchor = add(c, "Plain", None, Some(Anchor::default()));
        assert_eq!(empty_anchor.anchor, None);

        assert_eq!(comments::list(c, "agents.run", "run-1").unwrap().len(), 4);
        let inbox = comments::inbox(c, 50).unwrap();
        assert_eq!(inbox.len(), 2);
        assert_eq!(inbox.iter().find(|i| i.comment.id == root.id).unwrap().reply_count, 2);

        assert!(comments::update(c, &reply.id, None, Some(true)).is_err(), "replies can't be resolved");
        let resolved = comments::update(c, &root.id, None, Some(true)).unwrap();
        assert!(resolved.resolved);
        assert_eq!(comments::inbox(c, 50).unwrap().len(), 1);

        // A new reply reopens the thread.
        add(c, "One more thing", Some(&root.id), None);
        assert!(!comments::get(c, &root.id).unwrap().resolved);

        let edited = comments::update(c, &root.id, Some("Edited".into()), None).unwrap();
        assert_eq!(edited.body, "Edited");
        assert!(comments::update(c, &root.id, Some("   ".into()), None).is_err());

        comments::delete(c, &root.id).unwrap();
        assert_eq!(comments::list(c, "agents.run", "run-1").unwrap().len(), 1);
        assert!(comments::delete(c, &root.id).is_err());
    });
}

#[test]
fn comment_validation() {
    with_db(|c| {
        let bad = NewComment {
            target_kind: "agents.run".into(),
            target_id: "run-1".into(),
            anchor: None,
            body: "  ".into(),
            parent_id: None,
        };
        assert!(comments::add(c, bad).is_err());
        let root = add(c, "x", None, None);
        let wrong_target = NewComment {
            target_kind: "agents.run".into(),
            target_id: "run-2".into(),
            anchor: None,
            body: "reply".into(),
            parent_id: Some(root.id),
        };
        assert!(comments::add(c, wrong_target).is_err());
    });
}

#[test]
fn plain_text_comes_from_the_content() {
    with_db(|c| {
        let id = page(c, None, "P");
        let patch = PagePatch {
            content_json: Some(serde_json::to_string(&vec![super::append::paragraph("from content")]).unwrap()),
            ..Default::default()
        };
        pages::update(c, &id, patch).unwrap();
        let plain: String = c.query_row("SELECT plain_text FROM notes_pages WHERE id = ?1", [&id], |r| r.get(0)).unwrap();
        assert_eq!(plain, "from content");
    });
}

#[test]
fn a_save_from_a_stale_version_does_not_overwrite_appended_blocks() {
    with_db(|c| {
        let id = targets::daily(c, "2026-10-13").unwrap().meta.id;
        let opened = pages::get(c, &id).unwrap().meta.updated_at;
        std::thread::sleep(std::time::Duration::from_millis(5));
        super::append::append_blocks(c, &id, &[super::append::paragraph("from the tutor log")]).unwrap();
        let save = PagePatch {
            content_json: Some("[]".into()),
            base_updated_at: Some(opened),
            ..Default::default()
        };
        let err = pages::update(c, &id, save).unwrap_err();
        assert!(matches!(err, crate::core::error::AppError::Conflict(_)));
        assert!(pages::get(c, &id).unwrap().content_json.contains("from the tutor log"));
        let fresh = pages::get(c, &id).unwrap().meta.updated_at;
        let save = PagePatch { content_json: Some("[]".into()), base_updated_at: Some(fresh), ..Default::default() };
        pages::update(c, &id, save).unwrap();
    });
}

#[test]
fn trash_batches_restore_what_was_trashed_together() {
    with_db(|c| {
        let a = page(c, None, "A");
        let b = page(c, Some(&a), "B");
        let x = page(c, Some(&a), "X");
        pages::trash(c, &b).unwrap();
        pages::trash(c, &a).unwrap();
        assert_eq!(pages::list_trash(c).unwrap().len(), 2, "B was trashed on its own, so it is a root");
        pages::restore(c, &a, pages::RestoreMode::WithBatch).unwrap();
        assert!(pages::get(c, &x).unwrap().meta.deleted_at.is_none(), "trashed with A");
        assert!(pages::get(c, &b).unwrap().meta.deleted_at.is_some(), "trashed separately, stays");
        pages::trash(c, &a).unwrap();
        let alone = pages::restore(c, &x, pages::RestoreMode::Alone { fallback_parent: None }).unwrap();
        assert_eq!(alone.parent_id, None);
        assert!(pages::get(c, &a).unwrap().meta.deleted_at.is_some());
    });
}
