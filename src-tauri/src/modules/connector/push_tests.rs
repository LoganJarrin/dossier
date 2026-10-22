use super::*;

#[test]
fn unchanged_snapshots_are_skipped() {
    assert_eq!(decide(Some("abc"), "abc", false), Decision::Skip);
}

#[test]
fn changed_or_first_snapshots_are_pushed() {
    assert_eq!(decide(Some("abc"), "def", false), Decision::Push);
    assert_eq!(decide(None, "abc", false), Decision::Push);
}

#[test]
fn push_now_always_sends() {
    assert_eq!(decide(Some("abc"), "abc", true), Decision::Push);
}

#[tokio::test]
async fn prepare_reads_without_writing_and_reports_the_version() {
    let db = crate::modules::test_db();
    db.with(|c| crate::modules::study::seed::run(c).map(|_| ())).unwrap();
    db.with(|c| crate::core::settings::put(c, config::KEY_ENDPOINT, &"https://example.com")).unwrap();
    db.with(|c| Ok(c.execute("INSERT INTO study_courses(name) VALUES ('Physics')", [])?)).unwrap();
    let version = db.read_with(watch::version).unwrap();
    // test_db has no reader connection, so this runs with query_only on and
    // fails if anything on the snapshot path writes.
    let p = prepare(&db, false).await.unwrap();
    assert_eq!(p.seen, version);
    assert_eq!(p.decision, Decision::Push);
    assert!(!p.body.is_empty());
}
