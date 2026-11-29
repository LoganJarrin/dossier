//! Cutting PTY output into event-sized text batches without splitting a
//! UTF-8 character across two events (each batch is decoded on its own, so
//! a split character would turn into two replacement marks).

/// Bytes per output event; with one batch every ~16 ms this is ~4 MB/s.
pub const BATCH_CAP: usize = 64 * 1024;

/// How many leading bytes of `buf` (at most `cap`) can go out now. A
/// character whose bytes have not all arrived yet stays for the next batch;
/// when `last` is set (the shell is gone) everything goes.
pub fn sendable_len(buf: &[u8], cap: usize, last: bool) -> usize {
    let end = buf.len().min(cap);
    if last && end == buf.len() {
        return end;
    }
    let floor = end.saturating_sub(3);
    for i in (floor..end).rev() {
        let b = buf[i];
        if b & 0xC0 == 0x80 {
            continue;
        }
        let need = match b {
            0x00..=0x7F => 1,
            _ if b & 0xE0 == 0xC0 => 2,
            _ if b & 0xF0 == 0xE0 => 3,
            _ if b & 0xF8 == 0xF0 => 4,
            _ => 1,
        };
        return if i + need > end { i } else { end };
    }
    end
}

/// Take one batch off the front of `buf` as text.
pub fn take_batch(buf: &mut Vec<u8>, cap: usize, last: bool) -> Option<String> {
    let n = sendable_len(buf, cap, last);
    if n == 0 {
        return None;
    }
    let rest = buf.split_off(n);
    let head = std::mem::replace(buf, rest);
    Some(String::from_utf8_lossy(&head).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_characters_only() {
        assert_eq!(sendable_len(b"hello", 64, false), 5);
        let e = "é".as_bytes();
        assert_eq!(sendable_len(&[b'a', e[0]], 64, false), 1, "half of é waits");
        assert_eq!(sendable_len(&[b'a', e[0], e[1]], 64, false), 3);
        let crab = "🦀".as_bytes();
        for cut in 1..4 {
            let mut buf = b"ok ".to_vec();
            buf.extend_from_slice(&crab[..cut]);
            assert_eq!(sendable_len(&buf, 64, false), 3, "an emoji cut after {cut} byte(s) waits");
        }
        assert_eq!(sendable_len(&[e[0]], 64, true), 1, "the last batch sends what is left");
    }

    #[test]
    fn the_cap_never_splits_a_character() {
        let s = "aé".repeat(10);
        let bytes = s.as_bytes();
        // cap 2 lands between é's two bytes
        assert_eq!(sendable_len(bytes, 2, false), 1);
        assert_eq!(sendable_len(bytes, 3, false), 3);
        assert_eq!(sendable_len(bytes, 3, true), 3, "`last` does not lift the cap");
    }

    #[test]
    fn invalid_bytes_do_not_stall_the_stream() {
        assert_eq!(sendable_len(&[b'a', 0xFF, b'b'], 64, false), 3);
        assert_eq!(sendable_len(&[0x80, 0x80, 0x80, 0x80], 64, false), 4);
    }

    #[test]
    fn take_batch_keeps_the_tail() {
        let mut buf = "ab".as_bytes().to_vec();
        buf.push("é".as_bytes()[0]);
        assert_eq!(take_batch(&mut buf, 64, false).as_deref(), Some("ab"));
        assert_eq!(buf.len(), 1);
        assert_eq!(take_batch(&mut buf, 64, false), None);
        buf.push("é".as_bytes()[1]);
        assert_eq!(take_batch(&mut buf, 64, false).as_deref(), Some("é"));
        assert!(buf.is_empty());
    }
}
