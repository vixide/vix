//! OSC 7 working-directory announcements in a shell's output (T666), split
//! out of `lib.rs` so the crate root stays under the size ratchet.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use super::{add_or, sub_or};

/// Finds OSC 7 (`ESC ] 7 ; file://host/path` ended by BEL or `ESC \`) in the
/// bytes a shell prints, across chunk boundaries: the way a shell tells its
/// terminal where it is (T666). Everything else passes through untouched; the
/// scanner only watches.
#[derive(Debug, Default)]
pub struct Osc7Scanner {
    /// Unconsumed tail of the stream: a partial marker or an unterminated body,
    /// kept so a sequence split across two reads is still recognised. Bounded
    /// by [`OSC7_MAX`].
    carry: Vec<u8>,
}

/// The start of an OSC 7 sequence.
const OSC7: &[u8] = b"\x1b]7;";

/// The longest OSC 7 body kept while waiting for its terminator.
pub(crate) const OSC7_MAX: usize = 4096;

impl Osc7Scanner {
    /// Feed the next chunk of output; returns the last directory announced in
    /// it (or completed by it), if any.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut scan = vix_terminal::Osc7Scanner::default();
    /// // The sequence arrives split across two reads.
    /// assert_eq!(scan.feed(b"out\x1b]7;file://host/tm"), None);
    /// let dir = scan.feed(b"p/x\x07more").unwrap();
    /// assert_eq!(dir, std::path::PathBuf::from("/tmp/x"));
    /// ```
    pub fn feed(&mut self, bytes: &[u8]) -> Option<std::path::PathBuf> {
        self.carry.extend_from_slice(bytes);
        let mut found = None;
        let mut pos = 0;
        loop {
            let rest = self.carry.get(pos..).unwrap_or(&[]);
            let Some(at) = find_sub(rest, OSC7) else {
                // Keep a possible start of the marker split across chunks (the
                // longest proper prefix of `OSC7` that ends the data), discard the rest.
                let keep = (1..OSC7.len())
                    .rev()
                    .find(|&k| OSC7.get(..k).is_some_and(|prefix| rest.ends_with(prefix)))
                    .unwrap_or(0);
                pos = sub_or(self.carry.len(), keep, 0);
                break;
            };
            let body_at = add_or(add_or(pos, at, usize::MAX), OSC7.len(), usize::MAX);
            let body = self.carry.get(body_at..).unwrap_or(&[]);
            if let Some((len, term)) = osc_end(body) {
                if let Some(dir) = body.get(..len).and_then(parse_file_uri) {
                    found = Some(dir);
                }
                pos = add_or(add_or(body_at, len, usize::MAX), term, usize::MAX);
            } else {
                // Unterminated: wait for more, unless it is hopeless. Past
                // `OSC7_MAX` the sequence is junk; drop it all so `carry` stays bounded.
                pos = if body.len() > OSC7_MAX {
                    self.carry.len()
                } else {
                    add_or(pos, at, usize::MAX)
                };
                break;
            }
        }
        self.carry.drain(..pos);
        found
    }
}

/// Index of the first occurrence of `needle` in `hay`.
pub(crate) fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    // An empty needle has no windows to find.
    if needle.is_empty() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Where an OSC body ends: (body length, terminator length), for BEL or `ESC \`.
fn osc_end(body: &[u8]) -> Option<(usize, usize)> {
    body.iter().enumerate().find_map(|(i, &b)| match b {
        0x07 => Some((i, 1)),
        0x1b if body.get(add_or(i, 1, usize::MAX)) == Some(&b'\\') => Some((i, 2)),
        _ => None,
    })
}

/// The directory a `file://host/path` URI names (host ignored, `%XX`
/// decoded), or `None` for another scheme or a relative path.
fn parse_file_uri(uri: &[u8]) -> Option<std::path::PathBuf> {
    let uri = std::str::from_utf8(uri).ok()?;
    let rest = uri.strip_prefix("file://")?;
    // Everything before the first `/` after the scheme is the host; ignored,
    // since the terminal is always local to this process.
    let path = rest.get(rest.find('/')?..)?;
    // Percent-decode into raw bytes first and validate UTF-8 once at the end, so
    // multi-byte characters encoded as `%XX%XX` decode correctly.
    let mut bytes = Vec::new();
    let raw = path.as_bytes();
    let mut i = 0;
    while let Some(&byte) = raw.get(i) {
        if byte == b'%'
            && let Some(hex) = path.get(add_or(i, 1, usize::MAX)..add_or(i, 3, usize::MAX))
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            bytes.push(v);
            i = add_or(i, 3, usize::MAX);
        } else {
            bytes.push(byte);
            i = add_or(i, 1, usize::MAX);
        }
    }
    let mut text = String::from_utf8(bytes).ok()?;
    // `file:///C:/x` is the Windows path `C:/x`.
    let mut b = text.bytes();
    if matches!((b.next(), b.next(), b.next()), (Some(b'/'), Some(letter), Some(b':')) if letter.is_ascii_alphabetic())
    {
        text.remove(0);
    }
    Some(std::path::PathBuf::from(text))
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn a_body_of_exactly_the_most_bytes_waits_for_its_end() {
        let mut path = b"file:///".to_vec();
        path.resize(OSC7_MAX, b'a');
        let mut start = OSC7.to_vec();
        start.extend(&path);
        let mut s = Osc7Scanner::default();
        assert_eq!(s.feed(&start), None);
        let dir = s.feed(b"\x07").expect("ended in the next chunk");
        assert_eq!(dir.as_os_str().len(), OSC7_MAX - "file://".len());
    }

    #[test]
    fn an_escape_not_followed_by_a_backslash_does_not_end_the_body() {
        assert_eq!(osc_end(b"a\x1bX\x07"), Some((3, 1)));
        assert_eq!(osc_end(b"a\x1b\\"), Some((1, 2)));
    }
}
