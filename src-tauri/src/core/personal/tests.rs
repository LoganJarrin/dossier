use std::path::PathBuf;

use super::*;

fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("dossier-personal-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn problems(text: &str) -> String {
    parse(text).expect_err("should be rejected")
}

#[test]
fn the_example_parses_and_validates() {
    let cfg = parse(EXAMPLE).unwrap_or_else(|e| panic!("personal.example.toml is invalid:\n{e}"));
    assert_eq!(example(), cfg);
    assert_eq!(get(), &cfg, "before setup the example stands in");
}

/// The example documents every field, so each section has data.
#[test]
fn the_example_fills_every_section() {
    let c = example();
    assert!(!c.owner.name.is_empty() && !c.owner.github_users.is_empty() && c.owner.email.is_some());
    assert!(c.repos.len() >= 2 && c.repos.iter().all(|r| r.path.starts_with("~/code/example-") && !r.rules.is_empty()));
    let m = &c.mail_presets[0];
    assert!(m.subject_regex.is_some() && m.repo.is_some() && !m.projects.is_empty());

    let s = &c.study;
    assert!(!s.courses.is_empty() && s.courses.iter().all(|c| !c.title_words.is_empty()));
    assert!(s.sat.score_target.is_some() && s.sat.question_target > 0 && s.sat.weekly_pace > 0 && s.sat.bluebook_min_spacing_days > 0);
    assert!(!s.milestones.is_empty() && !s.app_checks.is_empty() && !s.albert_units.is_empty());
    assert!(s.timeline.iter().any(|t| t.day.is_some()) && s.timeline.iter().any(|t| t.day.is_none()));
    assert!(s.resources.iter().any(|r| r.url.starts_with("pl:")) && s.resources.iter().any(|r| r.url.starts_with("https://")));
    assert!(s.plan_markdown.contains("## ") && s.plan_markdown.contains("{{timeline:"));
    let b = &s.schedule.bell;
    assert!(b.arrive.is_some() && b.period_one.is_some() && b.period_one_early.is_some());
    let blocks: Vec<&BlockTemplate> = s.schedule.days.iter().flat_map(|d| &d.blocks).collect();
    assert!(blocks.iter().any(|b| b.morning) && blocks.iter().any(|b| b.school_only));
    assert!(blocks.iter().any(|b| b.start.is_some()) && blocks.iter().any(|b| b.start.is_none()));
    assert!(s.schedule.days.iter().any(|d| d.no_school_label.is_some()));
    assert!(s.courses.iter().any(|c| c.albert) && s.courses.iter().any(|c| c.weekly_sheet));
    assert!(s.courses.iter().any(|c| c.tutor_section.is_some() && c.hint.is_some()) && s.courses.iter().any(|c| c.callout.is_some()));
    assert!(!s.pages.plan.rows.is_empty() && !s.pages.plan.section_callouts.is_empty() && s.pages.plan.tracker_after.is_some());
    assert!(s.pages.resources.callout.is_some() && !s.pages.resources.groups.is_empty());
    let sc = &s.school;
    assert!(sc.free_period.is_some() && sc.tutorial.is_some() && sc.advisory.is_some() && sc.office_marker.is_some());
    assert!(s.tutor.subjects.len() >= 3 && s.tutor.subjects.iter().any(|t| !t.labels.is_empty()));

    let w = &c.workouts;
    assert!(!w.cardio_note.is_empty() && w.weekly_gain_target.is_some());
    assert!(!w.habits.is_empty() && !w.pattern_pools.is_empty() && !w.aliases.is_empty());
    let exercises: Vec<&Exercise> = w.program_versions.iter().flat_map(|v| &v.days).flat_map(|d| &d.exercises).collect();
    assert!(exercises.iter().any(|e| e.pattern.is_some()) && exercises.iter().any(|e| e.mode == "bw") && exercises.iter().any(|e| e.note.is_some()));
    assert!(w.diet_versions.iter().flat_map(|v| &v.meals).any(|m| m.snack));
}

/// Timeline lists and resource sections must fit the study tables' CHECK
/// constraints (course kinds and resource groups are free since study_008).
#[test]
fn the_example_fits_today_s_study_tables() {
    use crate::modules::study::vocab::{RESOURCE_SECTIONS, TIMELINE_LISTS};
    let s = example().study;
    assert!(s.resources.iter().all(|r| RESOURCE_SECTIONS.contains(&r.section.as_str())));
    assert!(s.timeline.iter().all(|t| TIMELINE_LISTS.contains(&t.list.as_str())));
}

#[test]
fn a_missing_file_falls_back_to_the_example() {
    let d = temp_dir();
    assert_eq!(load(&d), example());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn an_invalid_file_falls_back_to_the_example() {
    let d = temp_dir();
    std::fs::write(d.join(FILE_NAME), "this is = not [toml").unwrap();
    assert_eq!(load(&d), example());
    std::fs::write(d.join(FILE_NAME), "[owner]\nname = \"\"\n").unwrap();
    assert_eq!(load(&d), example(), "parses, but fails validation");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_valid_file_is_used() {
    let d = temp_dir();
    std::fs::write(d.join(FILE_NAME), "[owner]\nname = \"Sam\"\n").unwrap();
    let cfg = load(&d);
    assert_eq!(cfg.owner.name, "Sam");
    assert!(cfg.repos.is_empty() && cfg.mail_presets.is_empty() && cfg.study.courses.is_empty());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn problems_name_the_field() {
    assert!(problems("[owner]\nnam = \"x\"\n").contains("nam"), "unknown keys are rejected");
    assert!(problems("[owner]\nname = \"\"\n").contains("owner.name"));
    let bad_repo = "[owner]\nname = \"A\"\n[[repos]]\nname = \"a b\"\npath = \"code/x\"\nremote = \"x\"\n";
    let p = problems(bad_repo);
    assert!(p.contains("repos[0].name") && p.contains("repos[0].path") && p.contains("repos[0].remote"), "{p}");
    let dup = "[owner]\nname = \"A\"\n[[repos]]\nname = \"x\"\npath = \"~/x\"\nremote = \"o/x\"\n[[repos]]\nname = \"x\"\npath = \"~/y\"\nremote = \"o/y\"\n";
    assert!(problems(dup).contains("repos.name"));
    let mail = "[owner]\nname = \"A\"\n[[mail_presets]]\nname = \"M\"\nkind = \"slack\"\nsenders = []\nrepo = \"nope\"\nthread_title = \"T\"\nsubject_regex = \"(\"\n";
    let p = problems(mail);
    for f in ["mail_presets[0].kind", "mail_presets[0].senders", "mail_presets[0].repo", "mail_presets[0].subject_regex"] {
        assert!(p.contains(f), "{f} missing from:\n{p}");
    }
}

#[test]
fn practice_flags_week_rows_and_school_slots_are_checked() {
    let head = "[owner]\nname = \"A\"\n";
    let two = format!("{head}[[study.courses]]\nname = \"A\"\nkind = \"a\"\nalbert = true\n[[study.courses]]\nname = \"B\"\nkind = \"b\"\nalbert = true\nweekly_sheet = true\ntutor_section = \"B\"\n");
    let p = problems(&two);
    assert!(p.contains("more than one course has albert") && p.contains("courses[1].tutor_section"), "{p}");
    let p = problems(&format!("{head}[[study.week.rows]]\ntime = \"5:00\"\ncells = [\"a\"]\n"));
    assert!(p.contains("study.week.rows[0]"), "{p}");
    let p = problems(&format!("{head}[study.school]\nslots = [\"p1\", \"lunch\", \"period\"]\n"));
    assert!(p.contains("slots[1]") && p.contains("slots[2]"), "{p}");
    let p = problems(&format!("{head}[[study.pages.sat.rows]]\nlabel = \"T\"\ntone = \"loud\"\n"));
    assert!(p.contains("study.pages.sat.rows[0].tone"), "{p}");
}

#[test]
fn course_kinds_cannot_take_a_fixed_group_s_name() {
    let p = problems("[owner]\nname = \"A\"\n[[study.courses]]\nname = \"SAT prep\"\nkind = \"sat\"\n");
    assert!(p.contains("study.courses[0].kind") && p.contains("reserved"), "{p}");
    parse("[owner]\nname = \"A\"\n[[study.courses]]\nname = \"Art\"\nkind = \"art\"\n").unwrap();
}

fn with_schedule(days: &str) -> String {
    format!("[owner]\nname = \"A\"\n[study.schedule.bell]\narrive = \"07:00\"\nperiod_one = \"08:00\"\n{days}")
}

fn one_day(days: &str, block: &str) -> String {
    format!("[[study.schedule.days]]\ndays = {days}\nlabel = \"L\"\n[[study.schedule.days.blocks]]\n{block}\n")
}

#[test]
fn the_schedule_covers_each_weekday_once_with_sound_blocks() {
    let ok_block = "key = \"a\"\nlabel = \"A\"\ndetail = \"\"\ngroup = \"other\"";
    let all = one_day("[\"sun\", \"mon\", \"tue\", \"wed\", \"thu\", \"fri\", \"sat\"]", ok_block);
    parse(&with_schedule(&all)).unwrap();

    let p = problems(&with_schedule(&one_day("[\"mon\", \"mon\"]", ok_block)));
    assert!(p.contains("\"mon\" appears more than once") && p.contains("no template for sun"), "{p}");

    let rest = one_day("[\"sun\", \"tue\", \"wed\", \"thu\", \"fri\", \"sat\"]", ok_block);
    let mon = |block: &str| problems(&with_schedule(&format!("{rest}{}", one_day("[\"mon\"]", block))));
    let p = mon("key = \"a\"\nlabel = \"A\"\ndetail = \"\"\ngroup = \"chess\"\nstart = \"9:00\"");
    assert!(p.contains("blocks[0].group") && p.contains("is not an HH:MM time") && p.contains("both start and end"), "{p}");
    let p = mon("key = \"a\"\nlabel = \"A\"\ndetail = \"\"\ngroup = \"other\"\nstart = \"10:00\"\nend = \"09:00\"");
    assert!(p.contains("must start before it ends"), "{p}");
    let p = mon("key = \"m\"\nlabel = \"M\"\ndetail = \"\"\ngroup = \"other\"\nstart = \"06:30\"\nend = \"08:10\"\nmorning = true");
    assert!(p.contains("before bell.arrive") && p.contains("end before period 1"), "{p}");
    let p = mon("key = \"m\"\nlabel = \"M\"\ndetail = \"\"\ngroup = \"other\"\nmorning = true");
    assert!(p.contains("a morning block needs start and end"), "{p}");
}

#[test]
fn workouts_versions_are_dated_in_order_and_lifts_are_sound() {
    let text = "[owner]\nname = \"A\"\n\
        [[workouts.program_versions]]\nfrom = \"2026-02-01\"\n[[workouts.program_versions.days]]\nid = \"mon\"\ndow = 9\ntitle = \"T\"\ntag = \"\"\n\
        [[workouts.program_versions.days.exercises]]\nid = \"x\"\nname = \"X\"\nsets = 0\nrep_low = 9\nrep_high = 8\nmode = \"heavy\"\npattern = \"nope\"\n\
        [[workouts.program_versions]]\nfrom = \"2026-01-01\"\n[[workouts.program_versions.days]]\nid = \"mon\"\ndow = 1\ntitle = \"T\"\ntag = \"\"\nexercises = []\n";
    let p = problems(text);
    for f in ["days[0].dow", "exercises[0].sets", "exercises[0].rep_low", "exercises[0].mode", "exercises[0].pattern", "program_versions[1].from"] {
        assert!(p.contains(f), "{f} missing from:\n{p}");
    }
}

#[test]
fn the_owner_name_is_the_greeting_setting_s_default() {
    assert_eq!(setting_default(OWNER_NAME_KEY), Some(Value::String(get().owner.name.clone())));
    assert_eq!(setting_default("core.other"), None);
}
