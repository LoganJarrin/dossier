//! The "Daily brief" settings block: which sections show, in what order, and
//! whether the one-line focus is generated. Stored as JSON in the core
//! `settings` table under `home.brief`; read leniently so an old or hand-edited
//! value never breaks Home.

use rusqlite::Connection;
use serde::Deserialize;

use crate::core::error::AppResult;

pub const SETTINGS_KEY: &str = "home.brief";

/// Every section the brief knows, in default order.
pub const SECTION_IDS: [&str; 6] = ["calendar", "study", "training", "agents", "mail", "news"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefSettings {
    /// Visible sections in display order.
    pub visible: Vec<&'static str>,
    pub focus: bool,
}

impl Default for BriefSettings {
    fn default() -> Self {
        Self { visible: SECTION_IDS.to_vec(), focus: false }
    }
}

impl BriefSettings {
    pub fn shows(&self, id: &str) -> bool {
        self.visible.iter().any(|v| *v == id)
    }
}

#[derive(Deserialize, Default)]
struct RawSection {
    id: String,
    #[serde(default = "yes")]
    enabled: bool,
}

#[derive(Deserialize, Default)]
struct Raw {
    #[serde(default)]
    sections: Vec<RawSection>,
    #[serde(default)]
    focus: bool,
}

fn yes() -> bool {
    true
}

/// Parse the stored JSON. Unknown ids are ignored, duplicates keep their first
/// position, and sections missing from the list are appended (enabled), so a
/// section added in a later version shows up without a settings migration.
pub fn parse(json: Option<&str>) -> BriefSettings {
    let raw: Raw = json.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    let mut seen: Vec<&'static str> = Vec::new();
    let mut visible = Vec::new();
    for s in &raw.sections {
        let Some(id) = SECTION_IDS.iter().find(|k| **k == s.id) else { continue };
        if seen.contains(id) {
            continue;
        }
        seen.push(*id);
        if s.enabled {
            visible.push(*id);
        }
    }
    for id in SECTION_IDS {
        if !seen.contains(&id) {
            visible.push(id);
        }
    }
    BriefSettings { visible, focus: raw.focus }
}

pub fn load(c: &Connection) -> AppResult<BriefSettings> {
    let raw = crate::core::settings::raw(c, SETTINGS_KEY)?.map(|v| v.to_string());
    Ok(parse(raw.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_show_everything_without_focus() {
        let s = parse(None);
        assert_eq!(s.visible, SECTION_IDS.to_vec());
        assert!(!s.focus);
        assert_eq!(parse(Some("not json")), BriefSettings::default());
    }

    #[test]
    fn respects_order_toggles_and_appends_new_sections() {
        let s = parse(Some(
            r#"{"focus":true,"sections":[{"id":"agents","enabled":true},{"id":"calendar","enabled":false},
               {"id":"bogus"},{"id":"agents","enabled":false},{"id":"mail"}]}"#,
        ));
        assert!(s.focus);
        assert_eq!(s.visible, vec!["agents", "mail", "study", "training", "news"]);
        assert!(!s.shows("calendar"));
    }
}
