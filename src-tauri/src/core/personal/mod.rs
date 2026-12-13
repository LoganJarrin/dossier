//! The owner's personal data, kept out of the source: who they are, the
//! repositories agents seed, the mail automation presets, the study plan and
//! timetable, and the training program and diet. Read once at startup from
//! `<app data>/personal.toml`; when that file is missing or invalid the
//! embedded `personal.example.toml` (a fictional student) stands in, so a
//! fresh clone runs. An invalid file is logged and never stops the app.
//!
//! Every list here only seeds Dossier's database (once, or by stable key):
//! later edits in the app are not overwritten. Keys marked "persisted" are
//! stored in the database, so renaming one orphans its history.

mod validate;

use std::path::Path;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;

pub use validate::validate;

/// The file name inside the app data folder.
pub const FILE_NAME: &str = "personal.toml";
/// The fictional example, used when the owner's file is missing or invalid.
pub const EXAMPLE: &str = include_str!("../../../../personal.example.toml");
/// The settings key whose default is `owner.name` (the Home greeting).
pub const OWNER_NAME_KEY: &str = "core.ownerName";

static CONFIG: OnceLock<PersonalConfig> = OnceLock::new();

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonalConfig {
    pub owner: Owner,
    /// Repositories registered for agents on first launch (when none are).
    #[serde(default)]
    pub repos: Vec<RepoSeed>,
    /// Mail automation rules seeded once.
    #[serde(default)]
    pub mail_presets: Vec<MailPreset>,
    #[serde(default)]
    pub study: Study,
    #[serde(default)]
    pub workouts: Workouts,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    /// The Home greeting's name until Settings sets `core.ownerName`; 1–40 characters.
    pub name: String,
    /// The owner's GitHub logins (their pull requests count as theirs).
    #[serde(default)]
    pub github_users: Vec<String>,
    /// The Gmail account the mail presets watch; they stay off without it.
    #[serde(default)]
    pub email: Option<String>,
}

/// One repository agents can work in (`agents_repos`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoSeed {
    /// 1–60 letters, digits, '-', '_' or '.'; mail presets refer to it.
    pub name: String,
    /// `~/…` or absolute. Seeded only when it is a git checkout.
    pub path: String,
    /// GitHub `owner/repo`.
    pub remote: String,
    /// Appended to every agent's system prompt in this repository.
    #[serde(default)]
    pub rules: String,
}

/// A mail automation rule seeded once (`agents_mail_rules`). It starts
/// enabled when `owner.email` is a connected account and `repo` is registered.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailPreset {
    /// 1–60 characters.
    pub name: String,
    /// "sentry", "vercel" or "generic".
    pub kind: String,
    /// 1–10 addresses or domains.
    pub senders: Vec<String>,
    #[serde(default)]
    pub subject_regex: Option<String>,
    /// The repository (by `repos.name`) the agent works in.
    #[serde(default)]
    pub repo: Option<String>,
    /// Vercel project name → repository name, for deploy mail. Entries whose
    /// repository is not registered are dropped, like a missing `repo`.
    #[serde(default)]
    pub projects: std::collections::BTreeMap<String, String>,
    /// The long-lived thread's title, 1–72 characters.
    pub thread_title: String,
    /// "auto", "opus" or "fable".
    #[serde(default = "auto")]
    pub model: String,
}

fn auto() -> String {
    "auto".into()
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Study {
    /// Tracked courses, in order. `kind` is persisted and matches class
    /// titles from the school calendar through `title_words`.
    #[serde(default)]
    pub courses: Vec<Course>,
    #[serde(default)]
    pub sat: SatPlan,
    /// Project milestones (persisted by `key`).
    #[serde(default)]
    pub milestones: Vec<Milestone>,
    /// The applications checklist (persisted by `key`).
    #[serde(default)]
    pub app_checks: Vec<AppCheck>,
    /// The editable timeline, seeded once.
    #[serde(default)]
    pub timeline: Vec<TimelineItem>,
    /// Albert.io practice units, seeded once.
    #[serde(default)]
    pub albert_units: Vec<String>,
    /// The resource links, seeded once.
    #[serde(default)]
    pub resources: Vec<Resource>,
    /// The plan's prose, shown on the study pages.
    #[serde(default)]
    pub plan_markdown: String,
    #[serde(default)]
    pub schedule: Schedule,
    /// Header rows, subtitles and callouts of the study pages.
    #[serde(default)]
    pub pages: Pages,
    /// The week grid's rows around school; derived from `schedule` when empty.
    #[serde(default)]
    pub week: Week,
    /// How the school calendar names its periods.
    #[serde(default)]
    pub school: School,
    /// Subjects the tutor-session parser recognises.
    #[serde(default)]
    pub tutor: Tutor,
}

/// Each study page's optional texts. A page without them shows generic ones.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pages {
    #[serde(default)]
    pub plan: PlanPage,
    #[serde(default)]
    pub sat: Page,
    #[serde(default)]
    pub courses: Page,
    #[serde(default)]
    pub apps: Page,
    #[serde(default)]
    pub build: Page,
    #[serde(default)]
    pub resources: Page,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    /// The subtitle under the page title.
    #[serde(default)]
    pub description: Option<String>,
    /// Property rows under the title (on Build, between the active phase and the post count).
    #[serde(default)]
    pub rows: Vec<PageRow>,
    /// A callout (markdown, inline) at the page's callout spot.
    #[serde(default)]
    pub callout: Option<String>,
    /// A muted hint at the page's hint spot.
    #[serde(default)]
    pub hint: Option<String>,
    /// What an empty list says.
    #[serde(default)]
    pub empty: Option<String>,
    /// Resources only: the order of the link groups (course kinds and "sat");
    /// the courses in order, then SAT, when empty.
    #[serde(default)]
    pub groups: Vec<String>,
}

/// A property row: tags, then `text` (muted after tags, plain without).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageRow {
    pub label: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// "accent" or "outline"; plain tags when absent.
    #[serde(default)]
    pub tone: Option<String>,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanPage {
    #[serde(default)]
    pub description: Option<String>,
    /// Replace the default "SAT target" row.
    #[serde(default)]
    pub rows: Vec<PageRow>,
    /// Section heading → the title shown ("Validation" → "External validation").
    #[serde(default)]
    pub section_titles: std::collections::BTreeMap<String, String>,
    /// Section heading → a callout above the section's text.
    #[serde(default)]
    pub section_callouts: std::collections::BTreeMap<String, String>,
    /// The section the Tracker section follows; last when absent.
    #[serde(default)]
    pub tracker_after: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Week {
    /// Rows after the classes, in order. Empty: the timed blocks every
    /// weekday keeps without school.
    #[serde(default)]
    pub rows: Vec<WeekRowTemplate>,
    /// Weekend lines. Empty: Saturday's and Sunday's blocks.
    #[serde(default)]
    pub weekend: Vec<WeekendLine>,
}

/// `text` spans the five weekdays; `cells` gives one per weekday (Mon–Fri).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeekRowTemplate {
    pub time: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub cells: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeekendLine {
    /// The row label ("Sat").
    pub day: String,
    pub text: String,
}

/// Class titles carry a section number ("English 11 (1)"). These title
/// prefixes mark the special periods; each is optional.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct School {
    /// The free period: shown as "Free period", never a class.
    #[serde(default)]
    pub free_period: Option<String>,
    /// An in-school help period with its own grid row; not a class.
    #[serde(default)]
    pub tutorial: Option<String>,
    /// Homeroom, with its own grid row; lunch is the gap after it.
    #[serde(default)]
    pub advisory: Option<String>,
    /// An all-day event title shown as a corner tag, not as an item.
    #[serde(default)]
    pub office_marker: Option<String>,
    /// The grid's rows: "p1"…"p9" (numbered periods, in order), "tutorial",
    /// "advisory" and "lunch".
    #[serde(default = "default_slots")]
    pub slots: Vec<String>,
}

fn default_slots() -> Vec<String> {
    ["p1", "p2", "p3", "p4"].map(String::from).to_vec()
}

impl Default for School {
    fn default() -> Self {
        Self { free_period: None, tutorial: None, advisory: None, office_marker: None, slots: default_slots() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tutor {
    /// In order: a tie between subjects goes to neither, and a label goes to
    /// the first subject naming it.
    #[serde(default)]
    pub subjects: Vec<TutorSubject>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TutorSubject {
    pub name: String,
    /// A keyword with a space or symbol matches as a substring; a plain word
    /// matches a whole word, or a word prefix when it has five letters or more.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Other spellings of a section label that name the subject ("apphysics1").
    #[serde(default)]
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Course {
    pub name: String,
    /// Lowercase key, e.g. "physics" (persisted). Not "sat", "deep", "build"
    /// or "other".
    pub kind: String,
    /// Lowercase words that pick the kind out of a class or event title.
    #[serde(default)]
    pub title_words: Vec<String>,
    /// The name in charts and tutor-log subjects; `name` when absent.
    #[serde(default)]
    pub short_label: Option<String>,
    /// Practice sets per unit (`albert_units`) on this course. At most one course.
    #[serde(default)]
    pub albert: bool,
    /// The ungraded weekly sheet on this course. At most one course.
    #[serde(default)]
    pub weekly_sheet: bool,
    /// The tutor summary's section label for this course ("PRECALC"); the
    /// Albert or weekly-sheet details are read from it.
    #[serde(default)]
    pub tutor_section: Option<String>,
    /// Other spellings of `tutor_section` ("precalculus").
    #[serde(default)]
    pub tutor_aliases: Vec<String>,
    /// A muted hint under the course's practice panels.
    #[serde(default)]
    pub hint: Option<String>,
    /// A callout under the course's practice panels.
    #[serde(default)]
    pub callout: Option<String>,
}

impl Course {
    pub fn short(&self) -> &str {
        self.short_label.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SatPlan {
    /// The total score aimed for (400–1600).
    #[serde(default)]
    pub score_target: Option<i64>,
    /// Practice questions to answer before the test.
    #[serde(default)]
    pub question_target: i64,
    /// Questions a week to stay on pace.
    #[serde(default)]
    pub weekly_pace: i64,
    /// The fewest days between two full practice tests.
    #[serde(default)]
    pub bluebook_min_spacing_days: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Milestone {
    pub key: String,
    pub label: String,
    /// When it is due, as free text ("Feb–Mar 2027").
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppCheck {
    pub key: String,
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineItem {
    /// "sat", "apps" or "build".
    pub list: String,
    /// The label shown in the "when" column.
    pub when: String,
    pub what: String,
    /// `YYYY-MM-DD` when the item has a date.
    #[serde(default)]
    pub day: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    /// A course kind, or "sat".
    pub group: String,
    /// "channel", "primary", "unit", "extra" or "link".
    pub section: String,
    pub label: String,
    /// A full https URL, `pl:<id>` (YouTube playlist) or `v:<id>` (video).
    pub url: String,
    #[serde(default)]
    pub note: String,
}

/// The weekly study timetable: one template per weekday. On a weekday the
/// school calendar marks as having no classes, `school_only` blocks drop out
/// and `no_school_label` names the day.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    #[serde(default)]
    pub bell: Bell,
    /// Exactly one template per weekday, across all entries.
    #[serde(default)]
    pub days: Vec<DayTemplate>,
}

/// School bell times (`HH:MM`, 24-hour) that bound a morning block: it
/// starts at or after `arrive` and ends before `period_one_early`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bell {
    /// When the owner can be at school.
    #[serde(default)]
    pub arrive: Option<String>,
    /// Period 1 on a normal day.
    #[serde(default)]
    pub period_one: Option<String>,
    /// Period 1 on a day with the early (extended) first period.
    #[serde(default)]
    pub period_one_early: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DayTemplate {
    /// "sun", "mon", "tue", "wed", "thu", "fri" or "sat".
    pub days: Vec<String>,
    /// The day's label on a school day (and on weekends).
    pub label: String,
    /// The label on a weekday without school; `label` when absent.
    #[serde(default)]
    pub no_school_label: Option<String>,
    /// In display order.
    pub blocks: Vec<BlockTemplate>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockTemplate {
    /// Persisted with each day's ticks; unique within a day.
    pub key: String,
    pub label: String,
    pub detail: String,
    /// What the block serves: a course kind, or "deep", "sat", "build", "other".
    pub group: String,
    /// `HH:MM`, 24-hour; both or neither.
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub end: Option<String>,
    /// Dropped on a weekday without school.
    #[serde(default)]
    pub school_only: bool,
    /// The before-school block (at most one per day, timed, within the bell
    /// rules); summaries show it on school days.
    #[serde(default)]
    pub morning: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workouts {
    /// Shown under the day's lifts.
    #[serde(default)]
    pub cardio_note: String,
    /// Bodyweight gain aimed for, kg per week.
    #[serde(default)]
    pub weekly_gain_target: Option<f64>,
    /// Program versions, oldest first; each applies from its `from` date.
    #[serde(default)]
    pub program_versions: Vec<ProgramVersion>,
    /// Old lift names a renamed lift still answers to (history and ids).
    #[serde(default)]
    pub aliases: Vec<Alias>,
    /// Exercise rotation pools by movement pattern.
    #[serde(default)]
    pub pattern_pools: Vec<PatternPool>,
    /// Diet versions, oldest first.
    #[serde(default)]
    pub diet_versions: Vec<DietVersion>,
    /// Daily habits (persisted by `id`).
    #[serde(default)]
    pub habits: Vec<Habit>,
    /// Dated changes applied once to the program in effect (oldest first).
    #[serde(default)]
    pub split_updates: Vec<SplitUpdate>,
}

/// A dated change to the training split. It is applied once, as a version
/// dated the day it runs, and again after every import (a backup brings back
/// an older split). Whether it ran is persisted under its `date`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitUpdate {
    /// `YYYY-MM-DD`; names the update.
    pub date: String,
    /// Lifts with these patterns are removed, checked on every launch too.
    #[serde(default)]
    pub cut_patterns: Vec<String>,
    /// Lifts with these names are removed, checked on every launch too.
    #[serde(default)]
    pub cut_names: Vec<String>,
    /// Applied in order to each lift whose name matches.
    #[serde(default)]
    pub changes: Vec<ExerciseChange>,
    /// Pools whose lifts are replaced (a pool the database lacks is skipped).
    #[serde(default)]
    pub pools: Vec<PoolChange>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExerciseChange {
    /// Matched ignoring case and punctuation.
    pub name: String,
    /// Only on this day (`days.id`).
    #[serde(default)]
    pub day: Option<String>,
    #[serde(default)]
    pub rename: Option<String>,
    #[serde(default)]
    pub sets: Option<i64>,
    #[serde(default)]
    pub rep_low: Option<i64>,
    #[serde(default)]
    pub rep_high: Option<i64>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolChange {
    pub id: String,
    pub pool: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramVersion {
    /// `YYYY-MM-DD`.
    pub from: String,
    pub days: Vec<WorkoutDay>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkoutDay {
    pub id: String,
    /// 0 = Sunday … 6 = Saturday.
    pub dow: u32,
    pub title: String,
    pub tag: String,
    pub exercises: Vec<Exercise>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exercise {
    /// Stable key (persisted with every logged set), unique within a version.
    pub id: String,
    pub name: String,
    pub sets: i64,
    pub rep_low: i64,
    pub rep_high: i64,
    /// "weighted", "bw" (bodyweight) or "bw_plus" (bodyweight plus load).
    #[serde(default = "weighted")]
    pub mode: String,
    #[serde(default)]
    pub muscle: Option<String>,
    /// A `pattern_pools` id.
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub variants: Vec<String>,
}

fn weighted() -> String {
    "weighted".into()
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alias {
    pub name: String,
    /// Normalised old names (lowercase, words separated by single spaces).
    pub old_names: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternPool {
    pub id: String,
    pub label: String,
    /// Load increment, kg.
    pub step: f64,
    /// A pinned pool never rotates.
    #[serde(default)]
    pub pinned: bool,
    pub pool: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DietVersion {
    /// `YYYY-MM-DD`.
    pub from: String,
    #[serde(default)]
    pub label: String,
    pub meals: Vec<Meal>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meal {
    pub id: String,
    pub name: String,
    pub time: String,
    pub components: Vec<String>,
    pub calories: f64,
    pub protein: f64,
    #[serde(default)]
    pub snack: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Habit {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub detail: String,
    /// "daily", or "training" (only on days with a scheduled lift).
    pub schedule: String,
}

/// Parse and validate a personal.toml. Errors are one line per problem.
pub fn parse(text: &str) -> Result<PersonalConfig, String> {
    let cfg: PersonalConfig = toml::from_str(text).map_err(|e| e.to_string())?;
    validate(&cfg).map_err(|problems| problems.join("\n"))?;
    Ok(cfg)
}

/// The embedded example. It is checked by a unit test, so the empty config
/// below is only a guard against a broken build.
pub fn example() -> PersonalConfig {
    parse(EXAMPLE).unwrap_or_else(|e| {
        log::error!("personal: the built-in example is invalid: {e}");
        PersonalConfig::default()
    })
}

/// `<dir>/personal.toml`, or the example when it is missing or invalid.
pub fn load(dir: &Path) -> PersonalConfig {
    let path = dir.join(FILE_NAME);
    match std::fs::read_to_string(&path) {
        Ok(text) => match parse(&text) {
            Ok(cfg) => {
                log::info!("personal: loaded {}", path.display());
                cfg
            }
            Err(e) => {
                log::error!("personal: {} is invalid, using the built-in example instead:\n{e}", path.display());
                example()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            log::info!("personal: no {}; using the built-in example", path.display());
            example()
        }
        Err(e) => {
            log::error!("personal: could not read {}: {e}; using the built-in example", path.display());
            example()
        }
    }
}

/// Load the config from the app data folder. Called once, early in setup.
pub fn init(app_data_dir: &Path) {
    if CONFIG.set(load(app_data_dir)).is_err() {
        log::warn!("personal: config read before setup loaded it; keeping the first copy");
    }
}

/// The loaded config (the example before setup, as in unit tests).
pub fn get() -> &'static PersonalConfig {
    CONFIG.get_or_init(example)
}

/// The value `settings_get` returns for a key with no stored row.
pub fn setting_default(key: &str) -> Option<Value> {
    (key == OWNER_NAME_KEY).then(|| Value::String(get().owner.name.clone()))
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod owner_tests;
