//! Folders macOS guards with privacy prompts (TCC), kept out of the scan
//! unless the owner opts in (pure, plus a settings read).
//!
//! Reading inside any of these makes macOS ask "Dossier would like to access
//! files in your Desktop folder" or "…data from other apps" (macOS 14+ App
//! Data protection covers every other app's container). Folders guarded by
//! Full Disk Access fail silently instead, but are skipped all the same so the
//! scan never touches them. The walk does not even `stat` a skipped folder.

use rusqlite::Connection;

/// Settings key (core `settings` table): `true` to scan the folders below.
pub const INCLUDE_KEY: &str = "storage.includePrivate";
/// Set after a manual scan with private folders finished, so the owner has
/// already answered macOS's questions and an automatic rescan may include them.
pub const ASKED_KEY: &str = "storage.privateAsked";

/// Paths relative to the home folder. An entry ending in `*` matches any
/// sibling whose name starts with the rest (`CallHistoryDB`, `…Transactions`).
pub const PRIVATE: &[&str] = &[
    // Files and Folders (one prompt per folder).
    "Desktop",
    "Documents",
    "Downloads",
    "Pictures",
    "Movies",
    "Music",
    // Full Disk Access and other privacy classes.
    ".Trash",
    "Library/Mail",
    "Library/Messages",
    "Library/Safari",
    "Library/Calendars",
    "Library/Reminders",
    "Library/Photos",
    "Library/HomeKit",
    "Library/Cookies",
    "Library/Suggestions",
    "Library/Metadata/CoreSpotlight",
    "Library/IdentityServices",
    "Library/Accounts",
    "Library/PersonalizationPortrait",
    "Library/Biome",
    "Library/DoNotDisturb",
    "Library/Trial",
    "Library/Sharing",
    "Library/StatusKit",
    "Library/Assistant/SiriVocabulary",
    "Library/Autosave Information",
    // Other apps' data: every sandboxed app's container, Apple's and others'.
    "Library/Containers",
    "Library/Group Containers",
    "Library/Daemon Containers",
    "Library/Application Support/AddressBook",
    "Library/Application Support/CallHistory*",
    "Library/Application Support/com.apple.TCC",
    "Library/Application Support/Knowledge",
    "Library/Application Support/MobileSync",
    "Library/Application Support/FileProvider",
    "Library/Application Support/FaceTime",
    "Library/Application Support/CloudDocs",
    "Library/Application Support/com.apple.sharedfilelist",
];

/// What the grey "Private folders (not scanned)" tile lists.
pub const LABELS: &[&str] =
    &["Desktop", "Documents", "Downloads", "Pictures", "Movies", "Music", "Mail and Messages", "other apps' data"];

fn within(rel: &str, root: &str) -> bool {
    rel == root || (rel.len() > root.len() && rel.starts_with(root) && rel.as_bytes()[root.len()] == b'/')
}

fn matches(rel: &str, entry: &str) -> bool {
    match entry.strip_suffix('*') {
        // The prefix carries its parent folder, so it cannot match a cousin.
        Some(prefix) => rel.starts_with(prefix),
        None => within(rel, entry),
    }
}

/// `rel` (relative to home) is a protected folder or inside one.
pub fn is_private(rel: &str) -> bool {
    !rel.is_empty() && PRIVATE.iter().any(|e| matches(rel, e))
}

/// An absolute path inside home that is private.
pub fn is_private_path(path: &str, home: &str) -> bool {
    path.strip_prefix(home).and_then(|r| r.strip_prefix('/')).is_some_and(is_private)
}

/// Whether this scan may enter private folders. An automatic rescan only
/// does once a manual scan has already let macOS ask, so it never prompts.
pub fn scan_private(opt_in: bool, asked: bool, automatic: bool) -> bool {
    opt_in && (asked || !automatic)
}

fn read_bool(c: &Connection, key: &str) -> bool {
    crate::core::settings::get(c, key).unwrap_or(false)
}

pub fn include_private(c: &Connection) -> bool {
    read_bool(c, INCLUDE_KEY)
}

pub fn asked(c: &Connection) -> bool {
    read_bool(c, ASKED_KEY)
}

pub fn mark_asked(c: &Connection) -> crate::core::error::AppResult<()> {
    crate::core::settings::put(c, ASKED_KEY, &true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_folders_and_app_data_are_private() {
        for rel in [
            "Desktop",
            "Documents/x/y",
            "Downloads/big.dmg",
            "Pictures/Photos Library.photoslibrary",
            "Library/Mail/V10",
            "Library/Containers/com.apple.Notes",
            "Library/Containers/com.docker.docker/Data",
            "Library/Group Containers/group.com.apple.notes",
            "Library/Group Containers/UBF8T346G9.Office",
            "Library/Application Support/CallHistory",
            "Library/Application Support/CallHistoryDB",
            "Library/Application Support/CallHistoryTransactions/x",
            "Library/Application Support/com.apple.TCC/TCC.db",
            "Library/Metadata/CoreSpotlight/index",
            ".Trash",
        ] {
            assert!(is_private(rel), "{rel} must be skipped");
        }
    }

    #[test]
    fn caches_and_projects_are_not() {
        for rel in [
            "",
            "Library",
            "Library/Caches/Homebrew",
            "Library/Application Support",
            "Library/Application Support/Code",
            "Library/Developer/Xcode/DerivedData",
            "Library/Metadata",
            "Desktop-old",
            "DocumentsArchive",
            "worktrees/dossier-x",
            ".npm/_cacache",
        ] {
            assert!(!is_private(rel), "{rel}");
        }
    }

    #[test]
    fn absolute_paths() {
        assert!(is_private_path("/Users/o/Downloads/x.dmg", "/Users/o"));
        assert!(!is_private_path("/Users/o/.npm/_cacache", "/Users/o"));
        assert!(!is_private_path("/Users/other/Downloads", "/Users/o"));
        assert!(!is_private_path("/Users/o", "/Users/o"));
    }

    #[test]
    fn automatic_scans_never_prompt() {
        assert!(!scan_private(false, true, false), "off means off");
        assert!(scan_private(true, false, false), "a manual scan may ask once");
        assert!(!scan_private(true, false, true), "an automatic scan never asks first");
        assert!(scan_private(true, true, true));
    }

    #[test]
    fn settings_default_off_and_round_trip() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT)").unwrap();
        assert!(!include_private(&c) && !asked(&c));
        c.execute("INSERT INTO settings(key, value) VALUES (?1, 'true')", [INCLUDE_KEY]).unwrap();
        assert!(include_private(&c));
        mark_asked(&c).unwrap();
        mark_asked(&c).unwrap();
        assert!(asked(&c));
    }
}
