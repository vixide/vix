//! Typed conversions between character and byte offsets (T1023,
//! [`crate::offset`]): the one place the two units meet.

use super::Code;
use crate::offset::{ByteOffset, CharOffset};
use std::ops::Range;

impl Code {
    /// The byte offset of character `at`, clamped to the end of the buffer.
    #[must_use]
    pub fn byte_at(&self, at: CharOffset) -> ByteOffset {
        let at = at.get().min(self.content.len_chars());
        ByteOffset::new(self.content.char_to_byte(at))
    }

    /// The character at byte `at` (the one containing it, for a byte inside
    /// a multi-byte character), clamped to the end of the buffer.
    #[must_use]
    pub fn char_at(&self, at: ByteOffset) -> CharOffset {
        let at = at.get().min(self.content.len_bytes());
        CharOffset::new(self.content.byte_to_char(at))
    }

    /// [`Code::byte_at`] of both ends.
    #[must_use]
    pub fn byte_range(&self, range: Range<CharOffset>) -> Range<ByteOffset> {
        self.byte_at(range.start)..self.byte_at(range.end)
    }

    /// [`Code::char_at`] of both ends.
    #[must_use]
    pub fn char_range(&self, range: Range<ByteOffset>) -> Range<CharOffset> {
        self.char_at(range.start)..self.char_at(range.end)
    }
}
