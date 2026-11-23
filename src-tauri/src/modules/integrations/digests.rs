//! Stored daily digests (`integrations_digests`): the mail digest and the AI
//! news briefing, one JSON document per kind and day.

use rusqlite::{params, Connection, OptionalExtension};

use super::digest::MailDigest;
use super::news::briefing::Briefing;
use crate::core::error::AppResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mail,
    News,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Mail => "mail",
            Kind::News => "news",
        }
    }

    #[cfg(test)]
    pub fn parse(s: &str) -> AppResult<Kind> {
        match s {
            "mail" => Ok(Kind::Mail),
            "news" => Ok(Kind::News),
            _ => Err(crate::core::error::AppError::invalid("Digest kind must be mail or news.")),
        }
    }
}

pub fn save(c: &Connection, kind: Kind, day: &str, json: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO integrations_digests(kind, day, json) VALUES (?1, ?2, ?3)
         ON CONFLICT(kind, day) DO UPDATE SET json = excluded.json,
           created_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![kind.as_str(), day, json],
    )?;
    Ok(())
}

pub fn get(c: &Connection, kind: Kind, day: &str) -> AppResult<Option<String>> {
    Ok(c
        .query_row(
            "SELECT json FROM integrations_digests WHERE kind = ?1 AND day = ?2",
            params![kind.as_str(), day],
            |r| r.get(0),
        )
        .optional()?)
}

/// The day's mail digest, parsed. A stored document that no longer parses is an error.
pub fn mail(c: &Connection, day: &str) -> AppResult<Option<MailDigest>> {
    Ok(match get(c, Kind::Mail, day)? {
        Some(json) => Some(serde_json::from_str(&json)?),
        None => None,
    })
}

/// The day's AI news briefing, parsed.
pub fn news(c: &Connection, day: &str) -> AppResult<Option<Briefing>> {
    Ok(match get(c, Kind::News, day)? {
        Some(json) => Some(serde_json::from_str(&json)?),
        None => None,
    })
}

/// Most recent digest on or before `day` (so the widget still has something at 06:00).
pub fn latest(c: &Connection, kind: Kind, day: &str) -> AppResult<Option<(String, String)>> {
    Ok(c
        .query_row(
            "SELECT day, json FROM integrations_digests WHERE kind = ?1 AND day <= ?2 ORDER BY day DESC LIMIT 1",
            params![kind.as_str(), day],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digests_upsert_and_fall_back() {
        crate::modules::test_db()
            .with(|c| {
                save(c, Kind::Mail, "2026-10-05", "{\"a\":1}")?;
                save(c, Kind::Mail, "2026-10-05", "{\"a\":2}")?;
                assert_eq!(get(c, Kind::Mail, "2026-10-05")?.as_deref(), Some("{\"a\":2}"));
                assert!(get(c, Kind::Mail, "2026-10-06")?.is_none());
                assert!(get(c, Kind::News, "2026-10-05")?.is_none(), "kinds are kept apart");
                assert_eq!(latest(c, Kind::Mail, "2026-10-06")?.unwrap().0, "2026-10-05");
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn only_known_kinds_parse() {
        assert_eq!(Kind::parse("news").unwrap(), Kind::News);
        assert!(Kind::parse("other").is_err());
    }
}
