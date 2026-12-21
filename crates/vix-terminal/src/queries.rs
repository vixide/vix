//! Answers to the queries programs send the terminal (T1038): primary
//! device attributes (DA1), the device status report (DSR) and the cursor
//! position report (CPR).
//!
//! `vt100` parses a query and does nothing with it, so a program that waits
//! for the answer waits in vain: fish 4 sends DA1 after its other queries at
//! startup (kitty keyboard, XTVERSION, the background color, XTGETTCAP), and
//! DSR 6 and DA1 again before each prompt, and waits up to 10 seconds for the
//! DA1 answer before it draws anything. Every terminal answers DA1, and
//! answering it last is what tells a program the queries before it went
//! unanswered, so Vix answers DA1, DSR 5 and DSR 6 and leaves the rest
//! unanswered, as a terminal that lacks those features does.
//!
//! [`Queries`] finds the queries in a program's output across chunk
//! boundaries; [`Queries::process`] feeds the parser in pieces that end at
//! each query, so a cursor position is the one the program saw when it
//! asked.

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

use std::io::Write;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};

use crate::{ShellMarks, add_or};

/// The input side of a PTY, shared by the [`crate::Terminal`] (keys,
/// pastes) and the thread that writes the answers to the program's queries.
pub(crate) type SharedWriter = Arc<Mutex<Box<dyn Write + Send>>>;

/// The most answers to queries waiting to be written to the PTY; more are
/// dropped, so a program that floods queries and never reads its input
/// cannot stall the reader thread.
pub const REPLY_QUEUE: usize = 64;

/// The escape byte.
const ESC: u8 = 0x1b;

/// The most parameter, private-marker and intermediate bytes of a control
/// sequence the scanner keeps (a query has at most one); a longer sequence
/// is not a query.
const PARAMS_KEEP: usize = 8;

/// The answer to primary device attributes: a VT220-class terminal (62)
/// with ANSI color (22), as Ghostty answers. It claims nothing Vix's screen
/// does not do (no sixel graphics, no printer).
pub const DEVICE_ATTRIBUTES: &[u8] = b"\x1b[?62;22c";

/// The answer to a device status report: "OK".
pub const STATUS_OK: &[u8] = b"\x1b[0n";

/// A query Vix answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Query {
    /// Primary device attributes (DA1): `ESC [ c` or `ESC [ 0 c`.
    DeviceAttributes,
    /// Device status report (DSR 5): `ESC [ 5 n`.
    Status,
    /// Cursor position report (DSR 6): `ESC [ 6 n`.
    CursorPosition,
}

impl Query {
    /// The bytes that answer this query on `screen`: [`DEVICE_ATTRIBUTES`],
    /// [`STATUS_OK`], or `ESC [ <row> ; <column> R` with the cursor's
    /// place counted from 1 (from the top of the screen, as origin mode is
    /// not reported by `vt100`).
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_terminal::Query;
    ///
    /// let mut parser = vt100::Parser::new(
    ///     std::num::NonZeroU16::new(5).unwrap(),
    ///     std::num::NonZeroU16::new(20).unwrap(),
    ///     0,
    /// );
    /// parser.process(b"ab\r\ncd");
    /// assert_eq!(Query::CursorPosition.reply(parser.screen()), b"\x1b[2;3R");
    /// ```
    #[must_use]
    pub fn reply(self, screen: &vt100::Screen) -> Vec<u8> {
        match self {
            Query::DeviceAttributes => DEVICE_ATTRIBUTES.to_vec(),
            Query::Status => STATUS_OK.to_vec(),
            Query::CursorPosition => {
                let (row, col) = screen.cursor_position();
                let row = add_or(usize::from(row), 1, usize::MAX);
                let col = add_or(usize::from(col), 1, usize::MAX);
                format!("\x1b[{row};{col}R").into_bytes()
            }
        }
    }
}

/// Where the scanner is in an escape sequence.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Plain text.
    #[default]
    Ground,
    /// After `ESC`.
    Esc,
    /// Inside a control sequence (`ESC [`).
    Csi,
    /// Inside a string (OSC, DCS, SOS, PM or APC); BEL ends it when `bell`
    /// (an OSC), `ESC \` always.
    Text {
        /// Whether BEL ends it.
        bell: bool,
    },
    /// After `ESC` inside a string.
    TextEsc,
}

/// Finds the queries Vix answers in a program's output, across chunk
/// boundaries. It only watches; every byte still goes to the parser.
#[derive(Debug, Default, Clone)]
pub struct Queries {
    /// Where the scanner is.
    state: State,
    /// The control sequence's bytes between `ESC [` and its final byte.
    params: Vec<u8>,
    /// Whether the control sequence was longer than [`PARAMS_KEEP`].
    overflow: bool,
}

impl Queries {
    /// Scan `bytes`; returns each query found, with the offset just past its
    /// last byte in `bytes`, in order.
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_terminal::{Queries, Query};
    ///
    /// let mut queries = Queries::default();
    /// assert_eq!(queries.feed(b"\x1b[?u\x1b["), []);
    /// assert_eq!(queries.feed(b"0c"), [(2, Query::DeviceAttributes)]);
    /// ```
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<(usize, Query)> {
        let mut found = Vec::new();
        for (i, &b) in bytes.iter().enumerate() {
            match self.state {
                State::Ground => {
                    if b == ESC {
                        self.state = State::Esc;
                    }
                }
                State::Esc => self.after_esc(b),
                State::Csi => match b {
                    ESC => self.state = State::Esc,
                    0x18 | 0x1a => self.state = State::Ground,
                    0x20..=0x3f => {
                        // (`<=` is equivalent: no query has more than one byte.)
                        if self.params.len() < PARAMS_KEEP {
                            self.params.push(b);
                        } else {
                            self.overflow = true;
                        }
                    }
                    0x40..=0x7e => {
                        self.state = State::Ground;
                        if !self.overflow
                            && let Some(query) = query(&self.params, b)
                        {
                            found.push((add_or(i, 1, usize::MAX), query));
                        }
                    }
                    // C0 controls run inside a sequence without ending it.
                    _ => {}
                },
                State::Text { bell } => match b {
                    ESC => self.state = State::TextEsc,
                    0x07 if bell => self.state = State::Ground,
                    0x18 | 0x1a => self.state = State::Ground,
                    _ => {}
                },
                State::TextEsc => {
                    if b == b'\\' {
                        self.state = State::Ground;
                    } else {
                        // The ESC ended the string and starts a new sequence.
                        self.after_esc(b);
                    }
                }
            }
        }
        found
    }

    /// The byte after `ESC`.
    fn after_esc(&mut self, b: u8) {
        self.state = match b {
            b'[' => {
                self.params.clear();
                self.overflow = false;
                State::Csi
            }
            // Strings are tracked like the parser does, though no query can
            // tell: an ESC ends a string and starts a sequence as in Ground,
            // so the string arms (and the bell and cancel ones in Text) are
            // equivalent under mutation.
            b']' => State::Text { bell: true },
            b'P' | b'X' | b'^' | b'_' => State::Text { bell: false },
            ESC => State::Esc,
            _ => State::Ground,
        };
    }

    /// Parse `bytes` with `parse` (which feeds them to `parser`, through
    /// the marks), in pieces that end at each query, and return the answers
    /// to the queries among them, in order, to be written back to the
    /// program.
    pub fn process(
        &mut self,
        parser: &mut vt100::Parser,
        bytes: &[u8],
        mut parse: impl FnMut(&mut vt100::Parser, &[u8]),
    ) -> Vec<u8> {
        let mut replies = Vec::new();
        let mut from = 0;
        for (end, query) in self.feed(bytes) {
            parse(parser, bytes.get(from..end).unwrap_or_default());
            replies.extend(query.reply(parser.screen()));
            from = end;
        }
        parse(parser, bytes.get(from..).unwrap_or_default());
        replies
    }
}

impl Queries {
    /// Feed `bytes` to `parser` through `marks`, under their locks (the
    /// parser's first), and send the answers to the queries among them to
    /// `replies` (dropped when [`REPLY_QUEUE`] are already waiting). On a
    /// poisoned parser lock the output is dropped rather than panicking the
    /// reader and silently killing the terminal.
    pub(crate) fn absorb(
        &mut self,
        parser: &Mutex<vt100::Parser>,
        marks: &Mutex<ShellMarks>,
        bytes: &[u8],
        replies: &SyncSender<Vec<u8>>,
    ) {
        let answers = if let Ok(mut p) = parser.lock() {
            let mut marks = marks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.process(&mut p, bytes, |p, piece| marks.process(p, piece))
        } else {
            return;
        };
        if !answers.is_empty() {
            let _ = replies.try_send(answers);
        }
    }
}

/// Start the thread that writes answers to `writer`, and return where to
/// send them (at most [`REPLY_QUEUE`] wait; `try_send` drops the rest). The
/// reader never blocks on a program that is not reading its input; the
/// thread ends when the sender is dropped.
pub(crate) fn spawn_replier(writer: &SharedWriter) -> SyncSender<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(REPLY_QUEUE);
    let writer = Arc::clone(writer);
    std::thread::spawn(move || {
        for reply in rx {
            write_input(&writer, &reply);
        }
    });
    tx
}

/// Write `bytes` (when there are any) to the PTY's input. Errors are
/// ignored: a dead shell shows up through [`crate::Terminal::alive`].
pub(crate) fn write_input(writer: &SharedWriter, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let mut writer = writer
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = writer.write_all(bytes);
    let _ = writer.flush();
}

/// The query a control sequence with `params` (the bytes between `ESC [`
/// and the final byte) and final byte `last` is, if Vix answers it.
fn query(params: &[u8], last: u8) -> Option<Query> {
    match (last, params) {
        (b'c', b"" | b"0") => Some(Query::DeviceAttributes),
        (b'n', b"5") => Some(Query::Status),
        (b'n', b"6") => Some(Query::CursorPosition),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser(rows: u16, cols: u16) -> vt100::Parser {
        vt100::Parser::new(crate::nonzero(rows), crate::nonzero(cols), 10)
    }

    /// What fish 4.9 prints at startup and before each prompt, recorded.
    const FISH_STARTUP: &[u8] = b"\x1b[?u\x1b[>0q\x1b]11;?\x1b\\\x1b[?1049h\x1bP+q696e646e\x1b\\\x1bP+q71756572792d6f732d6e616d65\x1b\\\x1b[?1049l\x1b[0c";
    const FISH_PROMPT: &[u8] = b"\x1b]0;~\x1b\\\x1b[m\x1b]11;?\x1b\\\x1b[6n\x1b[0c\x1b[?2004h";

    #[test]
    fn the_queries_fish_waits_on_are_found_and_the_rest_are_not() {
        let mut q = Queries::default();
        assert_eq!(
            q.feed(FISH_STARTUP),
            [(FISH_STARTUP.len(), Query::DeviceAttributes)]
        );
        let found: Vec<Query> = q.feed(FISH_PROMPT).into_iter().map(|(_, q)| q).collect();
        assert_eq!(found, [Query::CursorPosition, Query::DeviceAttributes]);
    }

    #[test]
    fn a_recorded_fish_session_asks_at_startup_and_before_each_prompt() {
        let fish = include_bytes!("../tests/fixtures/osc133/fish4.bin");
        let found: Vec<Query> = Queries::default()
            .feed(fish)
            .into_iter()
            .map(|(_, q)| q)
            .collect();
        let prompt = [Query::CursorPosition, Query::DeviceAttributes];
        let want = [
            &[Query::DeviceAttributes][..],
            &prompt,
            &prompt,
            &prompt,
            &prompt,
        ]
        .concat();
        assert_eq!(found, want);
    }

    #[test]
    fn queries_split_across_chunks_are_found_once_at_their_end() {
        let stream = [FISH_STARTUP, FISH_PROMPT, b"\x1b[5n\x1b[c"].concat();
        let mut whole = Queries::default();
        let want = whole.feed(&stream);
        assert_eq!(want.len(), 5);
        for chunk in [1, 2, 3, 7, 64] {
            let mut q = Queries::default();
            let mut got = Vec::new();
            let mut base = 0;
            for piece in stream.chunks(chunk) {
                got.extend(q.feed(piece).into_iter().map(|(end, q)| (base + end, q)));
                base += piece.len();
            }
            assert_eq!(got, want, "chunks of {chunk}");
        }
    }

    #[test]
    fn look_alikes_are_not_queries() {
        let mut q = Queries::default();
        for bytes in [
            &b"\x1b[>c"[..], // DA2
            b"\x1b[=c",      // DA3
            b"\x1b[?6n",     // DECXCPR
            b"\x1b[1c",
            b"\x1b[66n",
            b"\x1b[0;0c",
            b"\x1b[000000000006n", // too long to be one
            b"\x1bc",              // a reset, not a query
            b"[6n",
            b"\x1b]2;\x1b[6n is a title?\x07", // no: ESC ends the title
            b"\x1bP\x07[6n\x1b\\",             // BEL does not end a DCS
            b"\x1b[6\x18n",                    // cancelled
        ] {
            let found = q.feed(bytes);
            if bytes.starts_with(b"\x1b]2;") {
                assert_eq!(found.len(), 1, "ESC inside a title starts a sequence");
            } else {
                assert_eq!(found, [], "{bytes:?}");
            }
        }
    }

    #[test]
    fn c0_controls_inside_a_query_do_not_end_it() {
        let mut q = Queries::default();
        assert_eq!(q.feed(b"\x1b[6\rn"), [(5, Query::CursorPosition)]);
    }

    #[test]
    fn each_query_is_answered_where_the_cursor_was_when_it_was_asked() {
        let mut p = parser(5, 10);
        let mut q = Queries::default();
        let mut parsed = Vec::new();
        let input = b"\x1b[6nab\x1b[6n\r\n\r\nxyz\x1b[6n\x1b[c\x1b[5n\x1b[0c";
        let replies = q.process(&mut p, input, |p, piece| {
            parsed.extend_from_slice(piece);
            p.process(piece);
        });
        assert_eq!(
            replies,
            [
                &b"\x1b[1;1R"[..],
                b"\x1b[1;3R",
                b"\x1b[3;4R",
                DEVICE_ATTRIBUTES,
                STATUS_OK,
                DEVICE_ATTRIBUTES,
            ]
            .concat()
        );
        assert_eq!(parsed, input, "every byte is parsed once, in order");
    }

    #[test]
    fn the_cursor_position_is_on_the_screen_shown_and_at_most_the_last_column() {
        let mut p = parser(3, 4);
        p.process(b"\x1b[?1049h\x1b[3;9H");
        assert_eq!(Query::CursorPosition.reply(p.screen()), b"\x1b[3;4R");
        p.process(b"\x1b[?1049l");
        assert_eq!(Query::CursorPosition.reply(p.screen()), b"\x1b[1;1R");
    }

    fn found(bytes: &[u8]) -> Vec<Query> {
        Queries::default()
            .feed(bytes)
            .into_iter()
            .map(|(_, q)| q)
            .collect()
    }

    #[test]
    fn an_escape_restarts_a_sequence_and_a_cancel_ends_one() {
        assert_eq!(
            found(b"\x1b[1\x1b[c"),
            [Query::DeviceAttributes],
            "ESC inside a CSI"
        );
        assert_eq!(
            found(b"\x1b\x1b[c"),
            [Query::DeviceAttributes],
            "ESC after ESC"
        );
        assert_eq!(found(b"\x1b[\x18c"), [], "CAN cancels the CSI");
        assert_eq!(found(b"\x1b[\x1a6n"), [], "SUB cancels the CSI");
    }

    #[test]
    fn absorb_sends_answers_only_when_there_are_some() {
        let parser = Mutex::new(parser(4, 20));
        let marks = Mutex::new(ShellMarks::default());
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut q = Queries::default();
        q.absorb(&parser, &marks, b"plain text", &tx);
        assert!(rx.try_recv().is_err(), "nothing to answer, nothing sent");
        q.absorb(&parser, &marks, b"\x1b[5n", &tx);
        assert_eq!(rx.try_recv().ok().as_deref(), Some(STATUS_OK));
    }
}
