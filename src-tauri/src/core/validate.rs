//! Shape checks for values that arrive from the webview or settings.

/// A plausible email address: non-empty, at most 254 bytes, has an `@`.
pub fn is_email(s: &str) -> bool {
    !s.is_empty() && s.len() <= 254 && s.contains('@')
}

/// `#rrggbb` only.
pub fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_colors() {
        assert!(is_hex_color("#3b82f6"));
        assert!(!is_hex_color("3b82f6"));
        assert!(!is_hex_color("#3b82fz"));
    }

    #[test]
    fn validates_emails() {
        assert!(is_email("a@b.co"));
        assert!(!is_email(""));
        assert!(!is_email("nobody"));
        assert!(!is_email(&format!("{}@x.co", "a".repeat(260))));
    }
}
