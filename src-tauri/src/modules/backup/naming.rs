//! Backup file names: `dossier-YYYY-MM-DD.sqlite3.zip`, holding one entry
//! `dossier-YYYY-MM-DD.sqlite3`. One backup per local calendar day; a second
//! backup on the same day replaces the first.

use chrono::NaiveDate;

pub const PREFIX: &str = "dossier-";
pub const ARCHIVE_SUFFIX: &str = ".sqlite3.zip";
pub const ENTRY_SUFFIX: &str = ".sqlite3";
/// Work files are written under this prefix and renamed into place.
pub const TEMP_PREFIX: &str = ".dossier-tmp-";

/// `dossier-2026-10-12.sqlite3.zip`
pub fn archive_name(day: NaiveDate) -> String {
    format!("{PREFIX}{}{ARCHIVE_SUFFIX}", day.format("%Y-%m-%d"))
}

/// `dossier-2026-10-12.sqlite3`, the database inside the archive.
pub fn entry_name(day: NaiveDate) -> String {
    format!("{PREFIX}{}{ENTRY_SUFFIX}", day.format("%Y-%m-%d"))
}

/// The day of a backup archive, or `None` for anything that is not exactly
/// one of ours. Doubles as the guard against path tricks in names that come
/// from the webview: only `dossier-YYYY-MM-DD.sqlite3.zip` passes.
pub fn parse_archive(name: &str) -> Option<NaiveDate> {
    let mid = name.strip_prefix(PREFIX)?.strip_suffix(ARCHIVE_SUFFIX)?;
    if mid.len() != 10 || !mid.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return None;
    }
    let day = NaiveDate::parse_from_str(mid, "%Y-%m-%d").ok()?;
    // Reject non-canonical spellings so a name maps to exactly one file.
    (archive_name(day) == name).then_some(day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn names_round_trip() {
        let day = d("2026-10-12");
        assert_eq!(archive_name(day), "dossier-2026-10-12.sqlite3.zip");
        assert_eq!(entry_name(day), "dossier-2026-10-12.sqlite3");
        assert_eq!(parse_archive(&archive_name(day)), Some(day));
    }

    #[test]
    fn rejects_foreign_and_malicious_names() {
        for bad in [
            "dossier-2026-10-12.sqlite3",
            "dossier-2026-02-30.sqlite3.zip",
            "dossier-2026-1-2.sqlite3.zip",
            "../dossier-2026-10-12.sqlite3.zip",
            "dossier-2026-10-12.sqlite3.zip/..",
            "dossier-../../x.sqlite3.zip",
            "other-2026-10-12.sqlite3.zip",
            ".dossier-tmp-abc.sqlite3.zip",
            "",
        ] {
            assert_eq!(parse_archive(bad), None, "{bad}");
        }
    }
}
