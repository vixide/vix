//! Offsets that say their unit (T1023). A buffer is addressed in
//! characters (the editor, carets, selections), while regex matches and
//! Tree-sitter nodes are in bytes, and both were plain `usize`: a byte
//! offset passed where a character was meant is a silent bug on any
//! non-ASCII text. [`CharOffset`] and [`ByteOffset`] keep the two apart:
//! there is no arithmetic between them and no `From` from one to the other,
//! so the only way across is through the buffer, with
//! [`Code::byte_at`](crate::code::Code::byte_at) and
//! [`Code::char_at`](crate::code::Code::char_at).

/// A position in a buffer counted in characters (Unicode scalar values).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CharOffset(usize);

/// A position in a buffer's UTF-8 text counted in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ByteOffset(usize);

impl CharOffset {
    /// The offset `chars` characters from the start.
    #[must_use]
    pub const fn new(chars: usize) -> Self {
        Self(chars)
    }

    /// The number of characters from the start.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

impl ByteOffset {
    /// The offset `bytes` bytes from the start.
    #[must_use]
    pub const fn new(bytes: usize) -> Self {
        Self(bytes)
    }

    /// The number of bytes from the start.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{ByteOffset, CharOffset};
    use crate::code::Code;

    fn code(text: &str) -> Code {
        Code::new(text, "text", None).unwrap()
    }

    #[test]
    fn conversions_go_through_the_buffer_and_agree_both_ways() {
        // "é" is two bytes, "🦀" four.
        let c = code("aé🦀b");
        let pairs = [(0, 0), (1, 1), (2, 3), (3, 7), (4, 8)];
        for (ch, by) in pairs {
            assert_eq!(
                c.byte_at(CharOffset::new(ch)),
                ByteOffset::new(by),
                "char {ch}"
            );
            assert_eq!(
                c.char_at(ByteOffset::new(by)),
                CharOffset::new(ch),
                "byte {by}"
            );
        }
    }

    #[test]
    fn an_offset_past_the_end_clamps_to_the_end() {
        let c = code("aé");
        assert_eq!(c.byte_at(CharOffset::new(99)), ByteOffset::new(3));
        assert_eq!(c.char_at(ByteOffset::new(99)), CharOffset::new(2));
    }

    #[test]
    fn a_byte_inside_a_character_is_that_character() {
        let c = code("aé");
        assert_eq!(
            c.char_at(ByteOffset::new(2)),
            CharOffset::new(1),
            "the second byte of é"
        );
    }

    #[test]
    fn ranges_convert_end_to_end() {
        let c = code("é ab é");
        let bytes = c.byte_range(CharOffset::new(2)..CharOffset::new(4));
        assert_eq!(bytes, ByteOffset::new(3)..ByteOffset::new(5));
        assert_eq!(c.char_range(bytes), CharOffset::new(2)..CharOffset::new(4));
    }

    #[test]
    fn the_types_order_and_unwrap() {
        assert!(CharOffset::new(1) < CharOffset::new(2));
        assert_eq!(ByteOffset::default().get(), 0);
        assert_eq!(CharOffset::new(5).get(), 5);
    }
}
