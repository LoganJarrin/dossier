use super::*;

fn ev(day: &str, s: &str, e: &str, t: &str, l: &str) -> CalEvent {
    CalEvent { day: day.into(), start: s.into(), end: e.into(), title: t.into(), location: l.into() }
}

fn d(s: &str) -> NaiveDate {
    day::parse(s).unwrap()
}

#[test]
fn class_and_free_period_detection() {
    assert!(is_class_title("English 11 (1)"));
    assert!(is_class_title("Help (11)"));
    assert!(!is_class_title("Math Summative"));
    assert!(!is_class_title("Meeting (Alex DOE)"));
    assert!(!is_class_title("Thing ()"));
    assert!(is_free_period("Study Hall (1)"));
    assert!(is_free_period("Study Hall"));
    assert!(!is_free_period("Study Halls tour"));
    assert_eq!(display_title("Study Hall (1)"), "Free period");
    assert!(!is_class(&ev("2026-10-06", "", "", "Study Hall (1)", "")));
}

#[test]
fn course_kinds() {
    assert_eq!(course_kind_of("Calculus (1)"), Some("precalc"));
    assert_eq!(course_kind_of("Calc unit 2 test"), Some("precalc"));
    assert_eq!(course_kind_of("Physics (1)"), Some("physics"));
    assert_eq!(course_kind_of("World History (2)"), Some("history"));
    assert_eq!(course_kind_of("English 11 (1)"), None);
}

#[test]
fn summatives_window_and_class_exclusion() {
    let events = vec![
        ev("2026-10-08", "", "", "Physics Summative", ""),
        ev("2026-10-08", "07:45", "09:05", "Physics (1)", "B-12"),
        ev("2026-10-30", "", "", "History Exam", ""),
        ev("2026-10-01", "", "", "Old quiz", ""),
        ev("2026-10-09", "", "", "Club fair", ""),
    ];
    let s = upcoming_summatives(&events, d("2026-10-06"), 14);
    assert_eq!(s.len(), 1);
    assert_eq!((s[0].kind, s[0].in_days), (Some("physics"), 2));
}

#[test]
fn class_titles_for_current_school_year() {
    let events = vec![
        ev("2025-09-01", "07:45", "09:05", "Chemistry II (1)", ""),
        ev("2026-09-01", "07:45", "09:05", "English 11 (1)", ""),
        ev("2026-09-02", "07:45", "09:05", "English 11 (1)", ""),
        ev("2026-09-02", "09:05", "09:35", "Help (11)", ""),
        ev("2026-09-02", "10:00", "11:00", "Study Hall (1)", ""),
    ];
    assert_eq!(class_titles(&events, d("2026-10-06")), vec!["English 11 (1)".to_string()]);
}

#[test]
fn grid_day_slots_classes_and_lunch() {
    let day = "2026-10-06";
    let events = vec![
        ev(day, "07:25", "07:45", "Physics (1)", "B-12"),
        ev(day, "07:45", "09:05", "Physics (1)", "B-12"),
        ev(day, "09:05", "09:35", "Help (11)", "B-12"),
        ev(day, "09:45", "11:05", "Study Hall (1)", "lib"),
        ev(day, "11:15", "11:45", "Homeroom 11 (7)", "B-20"),
        ev(day, "12:30", "13:50", "World History (2)", "C-4"),
        ev(day, "14:00", "15:20", "Calculus (1)", "C-7"),
        ev(day, "", "", "Office", ""),
        ev(day, "16:00", "17:00", "Club meeting", ""),
    ];
    let g = grid_day(day, &events);
    assert!(g.school);
    match &g.cells[0] {
        Cell::Event { title, start, end, .. } => {
            assert_eq!((title.as_str(), start.as_str(), end.as_str()), ("Physics (1)", "07:25", "09:05"));
        }
        other => panic!("p1 was {other:?}"),
    }
    assert!(matches!(&g.cells[2], Cell::Event { free: true, title, room, .. } if title == "Free period" && room.is_empty()));
    assert!(matches!(&g.cells[4], Cell::Event { title, start, end, .. } if title == "Lunch" && start == "11:45" && end == "12:30"));
    assert!(matches!(&g.cells[6], Cell::Event { title, .. } if title == "Calculus (1)"));
    assert_eq!(g.other.len(), 1);
    assert_eq!(g.other[0].title, "Club meeting");
}

#[test]
fn a_school_without_special_periods_lists_classes_in_order() {
    let s = School { free_period: None, tutorial: None, advisory: None, office_marker: None, slots: vec!["p1".into(), "p2".into()] };
    let day = "2026-10-06";
    let g = grid_day_in(&s, day, &[ev(day, "08:00", "09:00", "Help (1)", ""), ev(day, "09:00", "10:00", "Art (2)", ""), ev(day, "10:00", "11:00", "Music (3)", "")]);
    assert_eq!(slots_in(&s), vec![("p1".to_string(), "Period 1".to_string()), ("p2".to_string(), "Period 2".to_string())]);
    assert!(matches!(&g.cells[0], Cell::Event { title, .. } if title == "Help (1)"));
    assert_eq!(g.cells.len(), 2);
    assert_eq!(g.other.len(), 1, "a third class overflows into other");
    assert!(!free_in(&s, "Study Hall (1)"));
}

#[test]
fn grid_day_without_classes_is_not_school() {
    let g = grid_day("2026-10-10", &[ev("2026-10-10", "10:00", "11:00", "Dentist", ""), ev("2026-10-10", "", "", "Holiday", "")]);
    assert!(!g.school);
    assert_eq!(g.cells, vec![Cell::Empty; 7]);
    assert_eq!(g.other.len(), 1);
}

#[test]
fn missing_periods_read_as_free() {
    let day = "2026-10-07";
    let g = grid_day(day, &[ev(day, "07:45", "09:05", "English 11 (1)", "")]);
    assert_eq!(g.cells[2], Cell::Free);
    assert_eq!(g.cells[1], Cell::Empty);
}

#[test]
fn no_school_weekday_needs_later_import() {
    assert!(is_no_school_weekday(d("2026-10-06"), false, "2026-12-18"));
    assert!(!is_no_school_weekday(d("2026-10-06"), true, "2026-12-18"));
    assert!(!is_no_school_weekday(d("2026-10-10"), false, "2026-12-18"));
    assert!(!is_no_school_weekday(d("2027-01-05"), false, "2026-12-18"));
}

#[test]
fn merged_items_sort_all_day_first_and_own_before_imported() {
    let mut items = google_items("2026-10-06", &[
        ev("2026-10-06", "09:00", "10:00", "Imported", ""),
        ev("2026-10-06", "", "", "Office", ""),
    ]);
    assert_eq!(items.len(), 1, "office marker is not an item");
    items.push(CalItem {
        key: "m1".into(),
        source: "mine",
        start: "09:00".into(),
        end: String::new(),
        title: "Mine".into(),
        detail: String::new(),
        test: false,
        event_id: Some(1),
        assessment_id: None,
    });
    items.push(CalItem {
        key: "a1".into(),
        source: "assessment",
        start: String::new(),
        end: String::new(),
        title: "Unit 2".into(),
        detail: "Calculus".into(),
        test: true,
        event_id: None,
        assessment_id: Some(4),
    });
    sort_items(&mut items);
    let order: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(order, ["Unit 2", "Mine", "Imported"]);
}

#[test]
fn tests_for_tracked_courses_route_to_assessments() {
    let courses = vec![(1, Some("precalc".to_string())), (2, Some("physics".to_string())), (3, None)];
    assert_eq!(route_entry("test", "Calculus (1)", &courses), Route::Assessment(1));
    assert_eq!(route_entry("test", "Physics (1)", &courses), Route::Assessment(2));
    assert_eq!(route_entry("test", "World History (2)", &courses), Route::Event);
    assert_eq!(route_entry("event", "Physics (1)", &courses), Route::Event);
    assert_eq!(route_entry("test", "", &courses), Route::Event);
}
