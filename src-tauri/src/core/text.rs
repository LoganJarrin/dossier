//! Text helpers: HTML entity decoding, whitespace, truncation, fingerprints.

/// Decode the handful of HTML entities that appear in Gmail snippets and feeds.
pub fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        // Byte search: ';' is ASCII, so its index is always a char boundary, while
        // slicing at a fixed byte count could split a multi-byte char (“).
        let Some(semi) = tail.bytes().take(10).position(|b| b == b';') else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..semi];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Remove tags, decode entities and collapse whitespace.
pub fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    collapse_ws(&html_unescape(&out))
}

pub fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t.push('…');
    t
}

/// FNV-1a 64-bit as 16 hex digits: a stable, dependency-free fingerprint for
/// ids and change detection (not for anything security-related).
pub fn fnv1a_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The last `max` characters of `s`, trimmed, with a leading ellipsis when cut.
pub fn tail(s: &str, max: usize) -> String {
    let t = s.trim();
    let n = t.chars().count();
    if n <= max {
        return t.to_string();
    }
    format!("…{}", t.chars().skip(n - max).collect::<String>().trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescape_never_splits_multibyte_chars() {
        let title = "&A: The \u{201c}collision\u{201d} between AI, your brain, and society";
        assert_eq!(html_unescape(title), title);
        assert_eq!(html_unescape("&\u{2713}\u{2713}\u{2713}\u{2713}"), "&\u{2713}\u{2713}\u{2713}\u{2713}");
        assert_eq!(html_unescape("\u{201c}a&amp;b\u{201d}"), "\u{201c}a&b\u{201d}");
    }

    #[test]
    fn fnv_is_stable() {
        assert_eq!(fnv1a_hex(""), "cbf29ce484222325");
        assert_eq!(fnv1a_hex("a"), "af63dc4c8601ec8c");
        assert_ne!(fnv1a_hex("ab"), fnv1a_hex("ba"));
    }

    #[test]
    fn unescapes_entities() {
        assert_eq!(html_unescape("Tom&#39;s &amp; Jerry&quot;s &#x41; &bogus; &"), "Tom's & Jerry\"s A &bogus; &");
    }

    #[test]
    fn strips_html() {
        assert_eq!(strip_html("<p>Hello <b>world</b></p>\n\n&amp; more"), "Hello world & more");
    }

    #[test]
    fn truncates_by_chars() {
        assert_eq!(truncate_chars("héllo", 10), "héllo");
        assert_eq!(truncate_chars("héllo world", 5), "héll…");
    }

    #[test]
    fn tails_on_char_boundaries() {
        assert_eq!(tail("  short \n", 10), "short");
        assert_eq!(tail("abcdefghij", 4), "…ghij");
        assert_eq!(tail("ééééé", 2), "…éé");
    }
}
