//! Validation of a pasted secret iCal address. The address is a secret (anyone
//! holding it can read the calendar), so it is only ever stored in the
//! keychain and never echoed back in errors; the UI shows its host.

use reqwest::Url;

use crate::core::error::{AppError, AppResult};

pub const MAX_URL_LEN: usize = 2048;

/// Accept `https://…` or `webcal://…` (which is https by convention) and
/// return the https URL to fetch, without a fragment.
pub fn normalise_url(input: &str) -> AppResult<Url> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err(AppError::invalid("Paste the calendar's secret iCal address."));
    }
    if raw.len() > MAX_URL_LEN {
        return Err(AppError::invalid("That address is longer than 2048 characters, which is not a calendar link."));
    }
    if raw.chars().any(char::is_whitespace) {
        return Err(AppError::invalid("That address contains spaces; paste it again in one piece."));
    }
    let lower = raw.to_ascii_lowercase();
    let https = if let Some(rest) = strip_scheme(raw, &lower, "webcals://").or_else(|| strip_scheme(raw, &lower, "webcal://")) {
        format!("https://{rest}")
    } else if lower.starts_with("https://") {
        raw.to_string()
    } else if lower.starts_with("http://") {
        return Err(AppError::invalid(
            "That address uses plain http, which would send the secret link unencrypted. Use the https or webcal address.",
        ));
    } else {
        return Err(AppError::invalid("The address must start with https:// or webcal://."));
    };
    let mut url = Url::parse(&https).map_err(|_| AppError::invalid("That is not a valid web address."))?;
    if url.scheme() != "https" {
        return Err(AppError::invalid("The address must start with https:// or webcal://."));
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    if host.is_empty() {
        return Err(AppError::invalid("That address has no host name."));
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return Err(AppError::invalid("That address points at this computer, not at a calendar service."));
    }
    url.set_fragment(None);
    Ok(url)
}

fn strip_scheme<'a>(raw: &'a str, lower: &str, scheme: &str) -> Option<&'a str> {
    lower.starts_with(scheme).then(|| &raw[scheme.len()..])
}

/// The part of the address that is safe to show: its host.
pub fn display_host(url: &Url) -> String {
    url.host_str().unwrap_or_default().to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOGLE: &str = "https://calendar.google.com/calendar/ical/abc%40group.calendar.google.com/private-0123abcd/basic.ics";

    #[test]
    fn accepts_https_and_webcal() {
        assert_eq!(normalise_url(GOOGLE).unwrap().as_str(), GOOGLE);
        let w = normalise_url("  webcal://p51-caldav.icloud.com/published/2/MTIz  ").unwrap();
        assert_eq!(w.as_str(), "https://p51-caldav.icloud.com/published/2/MTIz");
        let w = normalise_url("WEBCAL://Example.org/a.ics#frag").unwrap();
        assert_eq!(w.as_str(), "https://example.org/a.ics");
        assert_eq!(display_host(&normalise_url(GOOGLE).unwrap()), "calendar.google.com");
        assert!(normalise_url("webcals://example.org/a.ics").is_ok());
    }

    #[test]
    fn rejects_everything_else() {
        for bad in [
            "",
            "   ",
            "http://example.org/a.ics",
            "ftp://example.org/a.ics",
            "example.org/a.ics",
            "https://",
            "https://exa mple.org/a.ics",
            "https://localhost/a.ics",
            "webcal://",
            "javascript:alert(1)",
        ] {
            assert!(normalise_url(bad).is_err(), "accepted {bad:?}");
        }
        assert!(normalise_url(&format!("https://example.org/{}", "a".repeat(MAX_URL_LEN))).is_err());
    }

    #[test]
    fn errors_never_echo_the_address() {
        let e = normalise_url("http://example.org/private-secret.ics").unwrap_err().to_string();
        assert!(!e.contains("private-secret"));
    }
}
