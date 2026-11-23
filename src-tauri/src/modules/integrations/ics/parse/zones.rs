//! TZID → chrono-tz zone. Feeds name zones in IANA form (Google), with a
//! vendor path prefix (`/mozilla.org/20050126_1/America/New_York`), or with
//! Windows names (Outlook/Exchange: "Pacific Standard Time"). Anything still
//! unknown falls back to the feed's VTIMEZONE, then its X-WR-TIMEZONE, then
//! the zone the caller chose.

use std::collections::HashMap;

use chrono_tz::Tz;

use super::lines::Component;

/// Windows zone ids → IANA (CLDR windowsZones.xml, territory 001).
const WINDOWS: &[(&str, &str)] = &[
    ("Dateline Standard Time", "Etc/GMT+12"),
    ("UTC-11", "Etc/GMT+11"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Pacific Standard Time (Mexico)", "America/Tijuana"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("Mountain Standard Time", "America/Denver"),
    ("Mountain Standard Time (Mexico)", "America/Mazatlan"),
    ("Central America Standard Time", "America/Guatemala"),
    ("Central Standard Time", "America/Chicago"),
    ("Central Standard Time (Mexico)", "America/Mexico_City"),
    ("Canada Central Standard Time", "America/Regina"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("Eastern Standard Time", "America/New_York"),
    ("Eastern Standard Time (Mexico)", "America/Cancun"),
    ("US Eastern Standard Time", "America/Indiana/Indianapolis"),
    ("Venezuela Standard Time", "America/Caracas"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("SA Western Standard Time", "America/La_Paz"),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Argentina Standard Time", "America/Argentina/Buenos_Aires"),
    ("SA Eastern Standard Time", "America/Cayenne"),
    ("UTC-02", "Etc/GMT+2"),
    ("Azores Standard Time", "Atlantic/Azores"),
    ("Cape Verde Standard Time", "Atlantic/Cape_Verde"),
    ("UTC", "Etc/UTC"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("Morocco Standard Time", "Africa/Casablanca"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Romance Standard Time", "Europe/Paris"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("W. Central Africa Standard Time", "Africa/Lagos"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("FLE Standard Time", "Europe/Kiev"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("Arabic Standard Time", "Asia/Baghdad"),
    ("E. Africa Standard Time", "Africa/Nairobi"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Afghanistan Standard Time", "Asia/Kabul"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("West Asia Standard Time", "Asia/Tashkent"),
    ("India Standard Time", "Asia/Kolkata"),
    ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Nepal Standard Time", "Asia/Kathmandu"),
    ("Central Asia Standard Time", "Asia/Almaty"),
    ("Bangladesh Standard Time", "Asia/Dhaka"),
    ("Myanmar Standard Time", "Asia/Yangon"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("Cen. Australia Standard Time", "Australia/Adelaide"),
    ("AUS Central Standard Time", "Australia/Darwin"),
    ("E. Australia Standard Time", "Australia/Brisbane"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("West Pacific Standard Time", "Pacific/Port_Moresby"),
    ("Tasmania Standard Time", "Australia/Hobart"),
    ("Central Pacific Standard Time", "Pacific/Guadalcanal"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("UTC+12", "Etc/GMT-12"),
    ("Fiji Standard Time", "Pacific/Fiji"),
    ("Tonga Standard Time", "Pacific/Tongatapu"),
];

/// A zone name on its own: IANA, a path ending in an IANA name, a Windows
/// id, or a UTC alias. `None` when nothing matches.
pub fn lookup(name: &str) -> Option<Tz> {
    let name = name.trim().trim_matches('"').trim();
    if name.is_empty() {
        return None;
    }
    if let Ok(tz) = name.parse::<Tz>() {
        return Some(tz);
    }
    if matches!(name.to_ascii_uppercase().as_str(), "Z" | "UTC" | "GMT" | "ETC/UTC" | "ETC/GMT") {
        return Some(chrono_tz::UTC);
    }
    if let Some(tz) = WINDOWS.iter().find(|(w, _)| w.eq_ignore_ascii_case(name)).and_then(|(_, iana)| iana.parse().ok()) {
        return Some(tz);
    }
    // "/mozilla.org/20050126_1/America/New_York" → try ever-shorter suffixes.
    let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
    (1..parts.len()).find_map(|i| parts[i..].join("/").parse::<Tz>().ok())
}

/// `+0700` / `-0430` → seconds east of UTC.
fn offset_seconds(s: &str) -> Option<i32> {
    let s = s.trim();
    let (sign, digits) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => (1, s),
    };
    let h: i32 = digits.get(0..2)?.parse().ok()?;
    let m: i32 = digits.get(2..4)?.parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
}

/// A VTIMEZONE with an unknown TZID: its `X-LIC-LOCATION`, or, when it has
/// no daylight rules, the fixed `Etc/GMT±h` zone of its standard offset.
fn from_definition(def: &Component) -> Option<Tz> {
    if let Some(tz) = def.prop("X-LIC-LOCATION").and_then(|p| lookup(&p.value)) {
        return Some(tz);
    }
    if def.children.iter().any(|c| c.kind == "DAYLIGHT") {
        return None;
    }
    let standard = def.children.iter().find(|c| c.kind == "STANDARD")?;
    let secs = offset_seconds(standard.value("TZOFFSETTO"))?;
    if secs % 3600 != 0 {
        return None;
    }
    let hours = secs / 3600;
    // Etc/GMT signs are inverted: Etc/GMT-7 is UTC+7.
    let name = if hours == 0 { "Etc/UTC".to_string() } else { format!("Etc/GMT{:+}", -hours) };
    name.parse().ok()
}

/// How one feed's TZIDs and floating times resolve.
#[derive(Debug, Clone)]
pub struct Zones {
    target: Tz,
    calendar: Option<Tz>,
    defined: HashMap<String, Tz>,
}

impl Zones {
    pub fn new(root: &Component, target: Tz) -> Self {
        let mut calendars = Vec::new();
        root.find_all("VCALENDAR", &mut calendars);
        let calendar = calendars.iter().find_map(|c| lookup(c.value("X-WR-TIMEZONE")));
        let mut defs = Vec::new();
        root.find_all("VTIMEZONE", &mut defs);
        let defined = defs
            .iter()
            .filter_map(|d| {
                let id = d.value("TZID").trim_matches('"').to_string();
                (!id.is_empty() && lookup(&id).is_none()).then_some(id).zip(from_definition(d))
            })
            .collect();
        Self { target, calendar, defined }
    }

    /// The zone a TZID names; never fails, falling back as described above.
    pub fn resolve(&self, tzid: &str) -> Tz {
        lookup(tzid)
            .or_else(|| self.defined.get(tzid.trim().trim_matches('"')).copied())
            .or(self.calendar)
            .unwrap_or(self.target)
    }

    /// Floating times (no `Z`, no TZID) are wall times wherever the reader is.
    pub fn floating(&self) -> Tz {
        self.target
    }
}
