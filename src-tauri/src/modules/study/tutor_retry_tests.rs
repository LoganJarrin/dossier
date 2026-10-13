use super::*;

fn d(s: &str) -> NaiveDate {
    day::parse(s).unwrap()
}

/// Tuesday 13 Oct 2026.
fn session() -> NaiveDate {
    d("2026-10-13")
}

fn one(text: &str) -> Retry {
    let (r, w) = find(text, session(), None, "Study");
    assert_eq!(r.len(), 1, "expected one retry in {text:?}, got {r:?} / {w:?}");
    r.into_iter().next().unwrap()
}

#[test]
fn clauses_split_on_semicolons_and_sentences_not_parentheses() {
    let c = clauses(
        "sign-convention habit, then the 5 kg block (worksheet p.2); retry 16 Oct: ramp parts (b)–(d) cold, positive directions written first. Two-pulley retry still 15 Oct.",
    );
    assert_eq!(
        c,
        vec![
            "sign-convention habit, then the 5 kg block (worksheet p.2)",
            "retry 16 Oct: ramp parts (b)–(d) cold, positive directions written first",
            "Two-pulley retry still 15 Oct",
        ]
    );
    assert_eq!(clauses("a (x; y) b"), vec!["a (x; y) b"]);
    assert_eq!(clauses("retry Oct. 16 the box"), vec!["retry Oct. 16 the box"]);
}

#[test]
fn session_example_one_next_line() {
    let next = "sign-convention habit, then the 5 kg block on the ramp (worksheet p.2); retry 16 Oct: ramp parts (b)–(d) cold, positive directions written first. Two-pulley retry still 15 Oct.";
    let (r, w) = find(next, session(), None, "Study");
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        r,
        vec![
            Retry {
                day: "2026-10-16".into(),
                subject: "Physics".into(),
                text: "ramp parts (b)–(d) cold, positive directions written first".into(),
            },
            Retry { day: "2026-10-15".into(), subject: "Physics".into(), text: "Two-pulley".into() },
        ]
    );
}

#[test]
fn session_example_two_next_line() {
    let next = "standard-form polynomials (factor first) and average rate of change; retry 16 Oct: h(x) = −2(x+3)(x−1)²(x−5), end behavior, zeros, h(x) ≥ 0, no hints.";
    let r = one(next);
    assert_eq!(r.day, "2026-10-16");
    assert_eq!(r.subject, "Calculus");
    assert_eq!(r.text, "h(x) = −2(x+3)(x−1)²(x−5), end behavior, zeros, h(x) ≥ 0, no hints");
}

#[test]
fn month_first_and_ordinal_forms() {
    assert_eq!(one("retry Oct 16 the incline").day, "2026-10-16");
    assert_eq!(one("retry Oct 16 the incline").text, "the incline");
    assert_eq!(one("retry October 20th: torque").day, "2026-10-20");
    assert_eq!(one("retry on 2 Nov the pulley").day, "2026-11-02");
    assert_eq!(one("retry 2026-10-30: friction").day, "2026-10-30");
}

#[test]
fn dates_without_a_year_take_the_next_occurrence() {
    assert_eq!(one("retry 5 Jan: logs").day, "2027-01-05");
    let (r, w) = find("retry 10 Oct: logs", session(), None, "Study");
    assert_eq!(r[0].day, "2027-10-10");
    assert_eq!(w.len(), 1, "a date just behind the session day is flagged");
    let (r, w) = find("retry 16 Oct 2026: logs", session(), None, "Study");
    assert_eq!(r[0].day, "2026-10-16");
    assert!(w.is_empty());
}

#[test]
fn relative_days_and_weekdays() {
    assert_eq!(one("retry tomorrow: the incline").day, "2026-10-14");
    assert_eq!(one("retry in 3 days: the incline").day, "2026-10-16");
    assert_eq!(one("retry in two weeks: unit circle").day, "2026-10-27");
    assert_eq!(one("retry next week: vectors").day, "2026-10-20");
    assert_eq!(one("retry Thu: the box").day, "2026-10-15");
    assert_eq!(one("retry on Tuesday: the box").day, "2026-10-20", "same weekday means next week");
    assert_eq!(one("retry today: the box").day, "2026-10-13");
}

#[test]
fn empty_retry_text_borrows_the_previous_clause() {
    let (r, _) = find("incline parts (b)–(d) cold; retry tomorrow.", session(), Some("Physics"), "Study");
    assert_eq!(r[0].text, "incline parts (b)–(d) cold");
    assert_eq!(r[0].subject, "Physics");
}

#[test]
fn subject_falls_back_to_label_then_session() {
    let (r, _) = find("retry tomorrow: problem 4", session(), Some("History"), "Study");
    assert_eq!(r[0].subject, "History");
    let (r, _) = find("retry tomorrow: problem 4", session(), None, "Spanish");
    assert_eq!(r[0].subject, "Spanish");
}

#[test]
fn retries_without_a_day_or_with_a_bad_day_warn() {
    let (r, w) = find("retry the incline soon", session(), None, "Study");
    assert!(r.is_empty());
    assert_eq!(w.len(), 1);
    let (r, w) = find("retry 31 Feb: the incline", session(), None, "Study");
    assert!(r.is_empty());
    assert_eq!(w.len(), 1);
    let (r, w) = find("no retries mentioned here? fine", session(), None, "Study");
    assert!(r.is_empty() && w.len() == 1);
    let (r, w) = find("just practice", session(), None, "Study");
    assert!(r.is_empty() && w.is_empty());
}

#[test]
fn a_calendar_date_wins_over_a_weekday_and_both_are_cut() {
    let r = one("retry Thu 22 Oct: the incline");
    assert_eq!(r.day, "2026-10-22");
    assert_eq!(r.text, "the incline");
    let r = one("retry on Thursday: the incline");
    assert_eq!((r.day.as_str(), r.text.as_str()), ("2026-10-15", "the incline"));
}
