//! Checks on a parsed personal.toml. Each problem names its field
//! (`study.schedule.days[1].blocks[0].start`) so the log line says what to fix.
//! The value lists mirror the enums and database constraints of the modules
//! that consume each section.

use std::collections::HashSet;

use chrono::{NaiveDate, NaiveTime};

use super::*;

const MAIL_KINDS: &[&str] = &["sentry", "vercel", "generic"];
const MODELS: &[&str] = &["auto", "opus", "fable"];
const TIMELINE_LISTS: &[&str] = &["sat", "apps", "build"];
const RESOURCE_SECTIONS: &[&str] = &["channel", "primary", "unit", "extra", "link"];
/// Block groups besides the course kinds.
const BLOCK_GROUPS: &[&str] = &["deep", "sat", "build", "other"];
const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const LOAD_MODES: &[&str] = &["weighted", "bw", "bw_plus"];
const HABIT_SCHEDULES: &[&str] = &["daily", "training"];

#[derive(Default)]
struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, at: impl std::fmt::Display, what: impl std::fmt::Display) {
        self.0.push(format!("{at}: {what}"));
    }

    fn check(&mut self, ok: bool, at: impl std::fmt::Display, what: &str) {
        if !ok {
            self.add(at, what);
        }
    }

    fn text(&mut self, at: impl std::fmt::Display, s: &str, max: usize) {
        let n = s.trim().chars().count();
        if n == 0 || n > max {
            self.add(at, format!("must be 1–{max} characters"));
        }
    }

    fn one_of(&mut self, at: impl std::fmt::Display, s: &str, allowed: &[&str]) {
        if !allowed.contains(&s) {
            self.add(at, format!("\"{s}\" is not one of {}", allowed.join(", ")));
        }
    }

    fn date(&mut self, at: impl std::fmt::Display, s: &str) {
        if NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err() {
            self.add(at, format!("\"{s}\" is not a YYYY-MM-DD date"));
        }
    }

    /// Each key once; reports the repeats.
    fn unique<'a>(&mut self, at: impl std::fmt::Display, keys: impl IntoIterator<Item = &'a str>) {
        let mut seen = HashSet::new();
        for k in keys {
            if !seen.insert(k) {
                self.add(&at, format!("\"{k}\" appears more than once"));
            }
        }
    }
}

fn is_slug(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn time(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M").ok().filter(|_| s.len() == 5)
}

/// Every problem in `cfg`; `Ok` when there are none.
pub fn validate(cfg: &PersonalConfig) -> Result<(), Vec<String>> {
    let mut p = Problems::default();
    owner(&mut p, &cfg.owner);
    repos(&mut p, &cfg.repos);
    mail(&mut p, &cfg.mail_presets, &cfg.repos);
    study(&mut p, &cfg.study);
    workouts(&mut p, &cfg.workouts);
    if p.0.is_empty() { Ok(()) } else { Err(p.0) }
}

fn owner(p: &mut Problems, o: &Owner) {
    p.text("owner.name", &o.name, 40);
    for (i, u) in o.github_users.iter().enumerate() {
        let ok = !u.is_empty() && u.len() <= 39 && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !u.starts_with('-');
        p.check(ok, format!("owner.github_users[{i}]"), "is not a GitHub login");
    }
    if let Some(e) = &o.email {
        let ok = e.split_once('@').is_some_and(|(a, d)| !a.is_empty() && d.contains('.')) && !e.contains(char::is_whitespace);
        p.check(ok, "owner.email", "is not an email address");
    }
}

fn repos(p: &mut Problems, repos: &[RepoSeed]) {
    for (i, r) in repos.iter().enumerate() {
        let at = |f: &str| format!("repos[{i}].{f}");
        let name_ok = !r.name.is_empty()
            && r.name.len() <= 60
            && r.name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        p.check(name_ok, at("name"), "must be 1–60 letters, digits, '-', '_' or '.'");
        p.check(r.path.starts_with("~/") || r.path.starts_with('/'), at("path"), "must start with ~/ or /");
        let remote_ok = r.remote.split_once('/').is_some_and(|(o, n)| !o.is_empty() && !n.is_empty() && !n.contains('/'));
        p.check(remote_ok, at("remote"), "must be a GitHub owner/repo");
        p.check(r.rules.len() <= 4000, at("rules"), "is longer than 4000 characters");
    }
    p.unique("repos.name", repos.iter().map(|r| r.name.as_str()));
}

fn mail(p: &mut Problems, presets: &[MailPreset], repos: &[RepoSeed]) {
    let known = |name: &str| repos.iter().any(|r| r.name == name);
    for (i, m) in presets.iter().enumerate() {
        let at = |f: &str| format!("mail_presets[{i}].{f}");
        p.text(at("name"), &m.name, 60);
        p.text(at("thread_title"), &m.thread_title, 72);
        p.one_of(at("kind"), &m.kind, MAIL_KINDS);
        p.one_of(at("model"), &m.model, MODELS);
        let senders = m.senders.iter().filter(|s| !s.trim().is_empty()).count();
        p.check((1..=10).contains(&senders), at("senders"), "needs 1 to 10 addresses or domains");
        if let Some(r) = &m.subject_regex {
            p.check(r.len() <= 300 && regex::Regex::new(r).is_ok(), at("subject_regex"), "is not a valid regular expression");
        }
        if let Some(r) = &m.repo {
            p.check(known(r.as_str()), at("repo"), "names no entry in [[repos]]");
        }
        for (project, repo) in &m.projects {
            let ok = !project.is_empty() && project.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
            p.check(ok, at("projects"), "has a key that is not a Vercel project name");
            p.check(known(repo.as_str()), format!("mail_presets[{i}].projects.{project}"), "names no entry in [[repos]]");
        }
    }
    p.unique("mail_presets.name", presets.iter().map(|m| m.name.as_str()));
}

fn study(p: &mut Problems, s: &Study) {
    for (i, c) in s.courses.iter().enumerate() {
        p.text(format!("study.courses[{i}].name"), &c.name, 80);
        p.check(is_slug(&c.kind), format!("study.courses[{i}].kind"), "must be a lowercase key");
        p.check(!BLOCK_GROUPS.contains(&c.kind.as_str()), format!("study.courses[{i}].kind"), "is reserved (sat, deep, build, other)");
        for w in &c.title_words {
            p.check(!w.is_empty() && *w == w.to_lowercase(), format!("study.courses[{i}].title_words"), "must be lowercase words");
        }
    }
    p.unique("study.courses.kind", s.courses.iter().map(|c| c.kind.as_str()));
    let kinds: Vec<&str> = s.courses.iter().map(|c| c.kind.as_str()).collect();

    if let Some(t) = s.sat.score_target {
        p.check((400..=1600).contains(&t), "study.sat.score_target", "must be 400–1600");
    }
    p.check(s.sat.question_target >= 0, "study.sat.question_target", "must not be negative");
    p.check(s.sat.weekly_pace >= 0, "study.sat.weekly_pace", "must not be negative");
    p.check(s.sat.bluebook_min_spacing_days >= 0, "study.sat.bluebook_min_spacing_days", "must not be negative");

    for (i, m) in s.milestones.iter().enumerate() {
        p.check(is_slug(&m.key), format!("study.milestones[{i}].key"), "must be a lowercase key");
        p.text(format!("study.milestones[{i}].label"), &m.label, 120);
    }
    p.unique("study.milestones.key", s.milestones.iter().map(|m| m.key.as_str()));
    for (i, c) in s.app_checks.iter().enumerate() {
        p.check(is_slug(&c.key), format!("study.app_checks[{i}].key"), "must be a lowercase key");
        p.text(format!("study.app_checks[{i}].label"), &c.label, 120);
    }
    p.unique("study.app_checks.key", s.app_checks.iter().map(|c| c.key.as_str()));
    for (i, t) in s.timeline.iter().enumerate() {
        p.one_of(format!("study.timeline[{i}].list"), &t.list, TIMELINE_LISTS);
        p.text(format!("study.timeline[{i}].what"), &t.what, 300);
        if let Some(d) = &t.day {
            p.date(format!("study.timeline[{i}].day"), d);
        }
    }
    for (i, u) in s.albert_units.iter().enumerate() {
        p.text(format!("study.albert_units[{i}]"), u, 120);
    }
    for (i, r) in s.resources.iter().enumerate() {
        let at = |f: &str| format!("study.resources[{i}].{f}");
        p.check(r.group == "sat" || kinds.contains(&r.group.as_str()), at("group"), "must be a course kind or \"sat\"");
        p.one_of(at("section"), &r.section, RESOURCE_SECTIONS);
        p.text(at("label"), &r.label, 200);
        let url_ok = r.url.starts_with("https://")
            || r.url.strip_prefix("pl:").or_else(|| r.url.strip_prefix("v:")).is_some_and(|id| {
                !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            });
        p.check(url_ok, at("url"), "must be an https URL, pl:<playlist id> or v:<video id>");
    }
    schedule(p, &s.schedule, &kinds);
    study_extras(p, s);
}

const TONES: &[&str] = &["accent", "outline"];

fn rows(p: &mut Problems, at: &str, rows: &[PageRow]) {
    for (i, r) in rows.iter().enumerate() {
        p.text(format!("{at}.rows[{i}].label"), &r.label, 40);
        if let Some(t) = &r.tone {
            p.one_of(format!("{at}.rows[{i}].tone"), t, TONES);
        }
    }
}

/// Course practice flags, page texts, the week grid, school periods and tutor subjects.
fn study_extras(p: &mut Problems, s: &Study) {
    p.check(s.courses.iter().filter(|c| c.albert).count() <= 1, "study.courses", "more than one course has albert = true");
    p.check(s.courses.iter().filter(|c| c.weekly_sheet).count() <= 1, "study.courses", "more than one course has weekly_sheet = true");
    for (i, c) in s.courses.iter().enumerate() {
        if c.tutor_section.is_some() {
            p.check(c.albert != c.weekly_sheet, format!("study.courses[{i}].tutor_section"), "needs exactly one of albert or weekly_sheet");
        }
    }
    let mut sections: Vec<String> = Vec::new();
    for c in &s.courses {
        sections.extend(c.tutor_section.iter().chain(&c.tutor_aliases).map(|l| l.to_lowercase()));
    }
    p.unique("study.courses.tutor_section", sections.iter().map(String::as_str));

    let pg = &s.pages;
    rows(p, "study.pages.plan", &pg.plan.rows);
    for (i, g) in pg.resources.groups.iter().enumerate() {
        p.check(g == "sat" || s.courses.iter().any(|c| &c.kind == g), format!("study.pages.resources.groups[{i}]"), "must be a course kind or \"sat\"");
    }
    for (name, page) in [("sat", &pg.sat), ("courses", &pg.courses), ("apps", &pg.apps), ("build", &pg.build), ("resources", &pg.resources)] {
        rows(p, &format!("study.pages.{name}"), &page.rows);
    }

    for (i, r) in s.week.rows.iter().enumerate() {
        let ok = if r.text.is_some() { r.cells.is_empty() } else { r.cells.len() == 5 };
        p.check(ok, format!("study.week.rows[{i}]"), "needs text, or five cells (Mon–Fri)");
    }

    let sc = &s.school;
    for (i, slot) in sc.slots.iter().enumerate() {
        let at = format!("study.school.slots[{i}]");
        let period = slot.strip_prefix('p').is_some_and(|n| n.len() == 1 && ('1'..='9').contains(&n.chars().next().unwrap_or('0')));
        match slot.as_str() {
            "tutorial" => p.check(sc.tutorial.is_some(), at, "needs school.tutorial"),
            "advisory" | "lunch" => p.check(sc.advisory.is_some(), at, "needs school.advisory"),
            _ => p.check(period, at, "must be p1–p9, tutorial, advisory or lunch"),
        }
    }
    p.unique("study.school.slots", sc.slots.iter().map(String::as_str));

    for (i, t) in s.tutor.subjects.iter().enumerate() {
        p.text(format!("study.tutor.subjects[{i}].name"), &t.name, 40);
    }
    p.unique("study.tutor.subjects.name", s.tutor.subjects.iter().map(|t| t.name.as_str()));
}

fn schedule(p: &mut Problems, s: &Schedule, kinds: &[&str]) {
    let mut bell = |f: &str, v: &Option<String>| -> Option<NaiveTime> {
        let v = v.as_deref()?;
        let t = time(v);
        if t.is_none() {
            p.add(format!("study.schedule.bell.{f}"), format!("\"{v}\" is not an HH:MM time"));
        }
        t
    };
    let arrive = bell("arrive", &s.bell.arrive);
    let period_one = bell("period_one", &s.bell.period_one);
    let early = bell("period_one_early", &s.bell.period_one_early);
    if let (Some(a), Some(p1)) = (arrive, period_one) {
        p.check(a < p1, "study.schedule.bell", "arrive must be before period_one");
    }
    if let (Some(e), Some(p1)) = (early, period_one) {
        p.check(e <= p1, "study.schedule.bell", "period_one_early must not be after period_one");
    }
    let first_bell = early.or(period_one);

    let mut covered: Vec<&str> = Vec::new();
    if !s.days.is_empty() {
        for (i, d) in s.days.iter().enumerate() {
            let at = format!("study.schedule.days[{i}]");
            p.check(!d.days.is_empty(), format!("{at}.days"), "names no weekday");
            for w in &d.days {
                p.one_of(format!("{at}.days"), w, &WEEKDAYS);
                covered.push(w.as_str());
            }
            p.text(format!("{at}.label"), &d.label, 60);
            if let Some(l) = &d.no_school_label {
                p.text(format!("{at}.no_school_label"), l, 60);
            }
            p.unique(format!("{at}.blocks.key"), d.blocks.iter().map(|b| b.key.as_str()));
            p.check(d.blocks.iter().filter(|b| b.morning).count() <= 1, &at, "has more than one morning block");
            for (j, b) in d.blocks.iter().enumerate() {
                block(p, &format!("{at}.blocks[{j}]"), b, kinds, arrive, first_bell);
            }
        }
        p.unique("study.schedule.days", covered.iter().copied());
        for w in WEEKDAYS {
            p.check(covered.contains(&w), "study.schedule.days", &format!("has no template for {w}"));
        }
    }
}

fn block(p: &mut Problems, at: &str, b: &BlockTemplate, kinds: &[&str], arrive: Option<NaiveTime>, first_bell: Option<NaiveTime>) {
    p.check(is_slug(&b.key), format!("{at}.key"), "must be a lowercase key");
    p.text(format!("{at}.label"), &b.label, 80);
    p.check(b.detail.chars().count() <= 200, format!("{at}.detail"), "is longer than 200 characters");
    p.check(
        BLOCK_GROUPS.contains(&b.group.as_str()) || kinds.contains(&b.group.as_str()),
        format!("{at}.group"),
        "must be a course kind, \"deep\", \"sat\", \"build\" or \"other\"",
    );
    let parse = |p: &mut Problems, f: &str, v: &Option<String>| -> Option<NaiveTime> {
        let v = v.as_deref()?;
        let t = time(v);
        if t.is_none() {
            p.add(format!("{at}.{f}"), format!("\"{v}\" is not an HH:MM time"));
        }
        t
    };
    let start = parse(&mut *p, "start", &b.start);
    let end = parse(&mut *p, "end", &b.end);
    p.check(b.start.is_some() == b.end.is_some(), at, "needs both start and end, or neither");
    if let (Some(s), Some(e)) = (start, end) {
        p.check(s < e, at, "must start before it ends");
    }
    if b.morning {
        p.check(start.is_some(), at, "a morning block needs start and end");
        if let (Some(s), Some(a)) = (start, arrive) {
            p.check(s >= a, at, "a morning block cannot start before bell.arrive");
        }
        if let (Some(e), Some(f)) = (end, first_bell) {
            p.check(e < f, at, "a morning block must end before period 1");
        }
    }
}

fn workouts(p: &mut Problems, w: &Workouts) {
    if let Some(g) = w.weekly_gain_target {
        p.check(g.is_finite() && (-2.0..=2.0).contains(&g), "workouts.weekly_gain_target", "must be between -2 and 2 kg a week");
    }
    let pools: Vec<&str> = w.pattern_pools.iter().map(|pp| pp.id.as_str()).collect();
    for (i, pp) in w.pattern_pools.iter().enumerate() {
        let at = format!("workouts.pattern_pools[{i}]");
        p.check(is_slug(&pp.id), format!("{at}.id"), "must be a lowercase key");
        p.check(pp.step.is_finite() && pp.step > 0.0, format!("{at}.step"), "must be above 0");
        p.check(!pp.pool.is_empty(), format!("{at}.pool"), "is empty");
    }
    p.unique("workouts.pattern_pools.id", pools.iter().copied());
    for (i, a) in w.aliases.iter().enumerate() {
        p.text(format!("workouts.aliases[{i}].name"), &a.name, 80);
        p.check(!a.old_names.is_empty(), format!("workouts.aliases[{i}].old_names"), "is empty");
    }
    dated(p, "workouts.program_versions", w.program_versions.iter().map(|v| v.from.as_str()));
    for (i, v) in w.program_versions.iter().enumerate() {
        program(p, &format!("workouts.program_versions[{i}]"), v, &pools);
    }
    dated(p, "workouts.diet_versions", w.diet_versions.iter().map(|v| v.from.as_str()));
    for (i, v) in w.diet_versions.iter().enumerate() {
        let at = format!("workouts.diet_versions[{i}]");
        p.check(!v.meals.is_empty(), &at, "has no meals");
        p.unique(format!("{at}.meals.id"), v.meals.iter().map(|m| m.id.as_str()));
        for (j, m) in v.meals.iter().enumerate() {
            let ok = m.calories.is_finite() && m.calories >= 0.0 && m.protein.is_finite() && m.protein >= 0.0;
            p.check(ok, format!("{at}.meals[{j}]"), "calories and protein must be 0 or more");
            p.text(format!("{at}.meals[{j}].name"), &m.name, 80);
        }
    }
    for (i, h) in w.habits.iter().enumerate() {
        p.check(is_slug(&h.id), format!("workouts.habits[{i}].id"), "must be a lowercase key");
        p.text(format!("workouts.habits[{i}].name"), &h.name, 80);
        p.one_of(format!("workouts.habits[{i}].schedule"), &h.schedule, HABIT_SCHEDULES);
    }
    p.unique("workouts.habits.id", w.habits.iter().map(|h| h.id.as_str()));
    dated(p, "workouts.split_updates", w.split_updates.iter().map(|u| u.date.as_str()));
    for (i, u) in w.split_updates.iter().enumerate() {
        for (j, c) in u.changes.iter().enumerate() {
            let at = format!("workouts.split_updates[{i}].changes[{j}]");
            p.text(format!("{at}.name"), &c.name, 80);
            if let Some(n) = &c.rename {
                p.text(format!("{at}.rename"), n, 80);
            }
            p.check(c.sets.is_none_or(|s| (1..=20).contains(&s)), format!("{at}.sets"), "must be 1–20");
            let low_ok = c.rep_low.is_none_or(|l| l >= 1 && c.rep_high.is_none_or(|h| l <= h));
            p.check(low_ok, format!("{at}.rep_low"), "must be 1 or more and at most rep_high");
        }
        for (j, pc) in u.pools.iter().enumerate() {
            p.check(!pc.pool.is_empty(), format!("workouts.split_updates[{i}].pools[{j}].pool"), "is empty");
        }
    }
}

/// Valid dates, strictly increasing.
fn dated<'a>(p: &mut Problems, at: &str, froms: impl Iterator<Item = &'a str>) {
    let mut last: Option<NaiveDate> = None;
    for (i, f) in froms.enumerate() {
        match NaiveDate::parse_from_str(f, "%Y-%m-%d") {
            Ok(d) => {
                p.check(last.is_none_or(|l| l < d), format!("{at}[{i}].from"), "must be after the previous version's");
                last = Some(d);
            }
            Err(_) => p.add(format!("{at}[{i}].from"), format!("\"{f}\" is not a YYYY-MM-DD date")),
        }
    }
}

fn program(p: &mut Problems, at: &str, v: &ProgramVersion, pools: &[&str]) {
    p.check(!v.days.is_empty(), at, "has no days");
    p.unique(format!("{at}.days.id"), v.days.iter().map(|d| d.id.as_str()));
    p.unique(format!("{at}.exercises.id"), v.days.iter().flat_map(|d| d.exercises.iter().map(|e| e.id.as_str())));
    let mut dows = HashSet::new();
    for (i, d) in v.days.iter().enumerate() {
        let at = format!("{at}.days[{i}]");
        p.check(d.dow <= 6, format!("{at}.dow"), "must be 0 (Sunday) to 6 (Saturday)");
        p.check(dows.insert(d.dow), format!("{at}.dow"), "repeats another day's weekday");
        p.text(format!("{at}.title"), &d.title, 80);
        for (j, e) in d.exercises.iter().enumerate() {
            let at = format!("{at}.exercises[{j}]");
            p.check(!e.id.trim().is_empty(), format!("{at}.id"), "is empty");
            p.text(format!("{at}.name"), &e.name, 80);
            p.check(e.sets >= 1 && e.sets <= 20, format!("{at}.sets"), "must be 1–20");
            p.check(e.rep_low >= 1 && e.rep_low <= e.rep_high, format!("{at}.rep_low"), "must be 1 or more and at most rep_high");
            p.one_of(format!("{at}.mode"), &e.mode, LOAD_MODES);
            if let Some(pat) = &e.pattern {
                p.check(pools.contains(&pat.as_str()), format!("{at}.pattern"), "names no pattern pool");
            }
        }
    }
}
