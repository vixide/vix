//! Shell integration marks (T1038): where each command's prompt, output and
//! end are, read from the OSC 133 marks the shell prints, so the overlay can
//! show whether a command succeeded, failed or still runs, jump between
//! commands, and select or copy one command's output.
//!
//! The marks are the `FinalTerm` ones every shell integration prints
//! (`iTerm2`, VS Code, Ghostty, `WezTerm`): `ESC ] 133 ; A` where a prompt starts, `B` where
//! the command line starts, `C` where the command's output starts and
//! `D ; <exit code>` where it ended, each ended by BEL or `ESC \`.
//!
//! A mark is placed where the cursor is when the parser reaches it, so the
//! output is fed to the parser in pieces that end at each mark. Lines are
//! counted from the first line the terminal printed: [`ShellMarks::scrolled`]
//! counts the lines that have scrolled off the top of the screen, which
//! `vt100` does not report, so each piece is parsed with the view scrolled one
//! line back and the count read from how far `vt100` moved it (it keeps a
//! scrolled-back view on the same lines). Pieces are at most [`PIECE`] bytes,
//! so the count is exact while a piece scrolls fewer lines than the scrollback
//! holds.

use std::collections::VecDeque;

use crate::{add_or, sub_or};

/// The most commands a terminal remembers; the oldest are forgotten first.
pub const MAX_COMMANDS: usize = 1000;

/// The most bytes parsed between two readings of the scroll count.
pub const PIECE: usize = 256;

/// The least scrollback marks are kept with: lines are counted by how far a
/// view one line back moves, which needs a line to move into.
pub const MIN_SCROLLBACK: usize = 2;

/// The longest OSC body the scanner keeps (an OSC 133 body is a few bytes).
const OSC_KEEP: usize = 64;

/// The escape byte.
const ESC: u8 = 0x1b;

/// How a command ended, or that it still runs: what the mark beside its
/// prompt shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CommandStatus {
    /// Its output started and it has not ended.
    Running,
    /// It ended with exit code 0.
    Succeeded,
    /// It ended with this non-zero exit code.
    Failed(i32),
    /// It ended without saying how (the next prompt came first).
    Finished,
}

/// One command the shell ran, its places as absolute lines (counted from the
/// first line the terminal printed) and cell columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Command {
    /// The line its prompt starts on (`A`).
    pub prompt: usize,
    /// Where its output starts (`C`), as (line, column); `None` until it runs.
    pub output: Option<(usize, u16)>,
    /// Where it ended (`D`, or the next prompt when no `D` came).
    pub end: Option<(usize, u16)>,
    /// The exit code the shell reported with `D`.
    pub exit: Option<i32>,
}

impl Command {
    /// A prompt on `line` whose command has not run yet.
    fn at(line: usize) -> Command {
        Command {
            prompt: line,
            output: None,
            end: None,
            exit: None,
        }
    }

    /// What the mark beside its prompt shows; `None` for a prompt whose
    /// command never ran (the live prompt, or Enter on an empty line).
    #[must_use]
    pub fn status(&self) -> Option<CommandStatus> {
        self.output?;
        Some(match (self.end, self.exit) {
            (None, _) => CommandStatus::Running,
            (Some(_), Some(0)) => CommandStatus::Succeeded,
            (Some(_), Some(code)) => CommandStatus::Failed(code),
            (Some(_), None) => CommandStatus::Finished,
        })
    }

    /// The first and last line (inclusive) of its output, or `None` when it
    /// printed nothing. A command still running has output up to `now`, the
    /// cursor's place. An end at column 0 ends the line before it.
    #[must_use]
    pub fn output_lines(&self, now: (usize, u16)) -> Option<(usize, usize)> {
        let (first, _) = self.output?;
        let (end, col) = self.end.unwrap_or(now);
        let last = if col == 0 { end.checked_sub(1)? } else { end };
        (last >= first).then_some((first, last))
    }
}

/// A mark from the shell (the body of an OSC 133 sequence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// `A`: a prompt starts.
    PromptStart,
    /// `B`: the command line starts (not used: the prompt line is enough).
    CommandStart,
    /// `C`: the command runs and its output follows.
    OutputStart,
    /// `D`, with the exit code when given.
    CommandEnd(Option<i32>),
}

/// What the scanner found in a chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    /// An OSC 133 mark.
    Mark(Mark),
    /// A private mode set or reset (`ESC [ ? … h` or `l`), which may switch
    /// to or from the alternate screen; it starts at the offset given.
    Mode(usize),
    /// Erase in display (`ESC [ n J`) with `n`, starting at the offset given.
    Erase(u16, usize),
    /// A full reset (`ESC c`).
    Reset,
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
    /// Inside an OSC body (`ESC ]`).
    Osc,
    /// After `ESC` inside an OSC body (`ESC \` ends it).
    OscEsc,
}

/// Finds OSC 133 marks, private mode changes, erases and resets in a shell's
/// output, across chunk boundaries. It only watches; every byte still goes to
/// the parser.
#[derive(Debug, Default, Clone)]
struct Scanner {
    /// Where the scanner is.
    state: State,
    /// The OSC body so far (at most [`OSC_KEEP`] bytes).
    osc: Vec<u8>,
    /// Whether the OSC body was longer than [`OSC_KEEP`] (so not a mark).
    overflow: bool,
    /// The control sequence being read.
    csi: Csi,
}

/// What the scanner has read of a control sequence (`ESC [`).
#[derive(Debug, Default, Clone, Copy)]
struct Csi {
    /// Whether it has had any byte yet.
    seen: bool,
    /// Whether it is private (`?` first).
    private: bool,
    /// Its one numeric parameter so far.
    param: u16,
    /// Whether it has anything but one number (several parameters, intermediates).
    other: bool,
}

impl Scanner {
    /// Scan `bytes`; returns what was found, each with the offset just past
    /// its last byte in `bytes`, in order.
    fn feed(&mut self, bytes: &[u8]) -> Vec<(usize, Found)> {
        let mut found = Vec::new();
        // Where the current sequence started in this chunk (0 when it
        // started in an earlier one).
        let mut start = 0;
        for (i, &b) in bytes.iter().enumerate() {
            let next = add_or(i, 1, usize::MAX);
            match self.state {
                State::Ground => {
                    if b == ESC {
                        self.state = State::Esc;
                        start = i;
                    }
                }
                State::Esc => self.after_esc(b, i, &mut start, &mut found),
                State::Csi => self.in_csi(b, i, start, &mut found),
                State::Osc => match b {
                    0x07 => self.finish_osc(next, &mut found),
                    ESC => self.state = State::OscEsc,
                    // Equivalent if deleted: a kept CAN or SUB spoils the body
                    // (`133;A\x18` is no mark), so no mark is found either way.
                    0x18 | 0x1a => self.state = State::Ground,
                    _ if self.osc.len() < OSC_KEEP => self.osc.push(b),
                    _ => self.overflow = true,
                },
                State::OscEsc => {
                    if b == b'\\' {
                        self.finish_osc(next, &mut found);
                    } else {
                        // The ESC ended the OSC and starts a new sequence.
                        start = sub_or(i, 1, 0);
                        self.after_esc(b, i, &mut start, &mut found);
                    }
                }
            }
        }
        found
    }

    /// The byte after `ESC`, at offset `i`.
    fn after_esc(&mut self, b: u8, i: usize, start: &mut usize, found: &mut Vec<(usize, Found)>) {
        self.state = match b {
            b']' => {
                self.osc.clear();
                self.overflow = false;
                State::Osc
            }
            b'[' => {
                self.csi = Csi::default();
                State::Csi
            }
            b'c' => {
                found.push((add_or(i, 1, usize::MAX), Found::Reset));
                State::Ground
            }
            ESC => {
                *start = i;
                State::Esc
            }
            _ => State::Ground,
        };
    }

    /// A byte of a control sequence that started at `start`.
    fn in_csi(&mut self, b: u8, i: usize, start: usize, found: &mut Vec<(usize, Found)>) {
        let first = !self.csi.seen;
        self.csi.seen = true;
        match b {
            ESC => self.state = State::Esc,
            0x18 | 0x1a => self.state = State::Ground,
            b'?' if first => self.csi.private = true,
            b'0'..=b'9' => {
                let digit = char::from(b)
                    .to_digit(10)
                    .and_then(|d| u16::try_from(d).ok());
                match digit.and_then(|d| self.csi.param.checked_mul(10)?.checked_add(d)) {
                    Some(v) => self.csi.param = v,
                    None => self.csi.other = true,
                }
            }
            0x20..=0x3f => self.csi.other = true,
            0x40..=0x7e => {
                self.state = State::Ground;
                let next = add_or(i, 1, usize::MAX);
                if self.csi.private && matches!(b, b'h' | b'l') {
                    found.push((next, Found::Mode(start)));
                } else if !self.csi.private && !self.csi.other && b == b'J' {
                    found.push((next, Found::Erase(self.csi.param, start)));
                }
            }
            // C0 controls run inside a sequence without ending it.
            _ => {}
        }
    }

    /// The OSC body is complete (its terminator ends at `next`).
    fn finish_osc(&mut self, next: usize, found: &mut Vec<(usize, Found)>) {
        self.state = State::Ground;
        if !self.overflow
            && let Some(mark) = parse_mark(&self.osc)
        {
            found.push((next, Found::Mark(mark)));
        }
    }
}

/// The mark an OSC body is (`133;A`, `133;D;1`, …), if it is one.
fn parse_mark(body: &[u8]) -> Option<Mark> {
    let rest = body.strip_prefix(b"133;")?;
    let mut parts = rest.split(|&b| b == b';');
    let mark = match parts.next()? {
        b"A" => Mark::PromptStart,
        b"B" => Mark::CommandStart,
        b"C" => Mark::OutputStart,
        b"D" => Mark::CommandEnd(
            parts
                .next()
                .and_then(|code| std::str::from_utf8(code).ok())
                .and_then(|code| code.parse().ok()),
        ),
        _ => return None,
    };
    Some(mark)
}

/// The commands of one terminal, and the count of lines scrolled off its
/// screen that places them. Fed every byte the shell prints, through
/// [`ShellMarks::process`], in place of `vt100::Parser::process`.
#[derive(Debug, Default, Clone)]
pub struct ShellMarks {
    /// Finds the marks in the output.
    scanner: Scanner,
    /// The commands, oldest first (at most [`MAX_COMMANDS`]).
    commands: VecDeque<Command>,
    /// Lines scrolled off the top of the normal screen since the terminal opened.
    scrolled: usize,
    /// The first line the scrollback still holds.
    oldest: usize,
}

impl ShellMarks {
    /// Parse `bytes` into `parser`, noting the marks among them.
    ///
    /// # Examples
    ///
    /// ```
    /// use vix_terminal::{CommandStatus, ShellMarks};
    ///
    /// let mut parser = vt100::Parser::new(
    ///     std::num::NonZeroU16::new(5).unwrap(),
    ///     std::num::NonZeroU16::new(20).unwrap(),
    ///     100,
    /// );
    /// let mut marks = ShellMarks::default();
    /// marks.process(&mut parser, b"\x1b]133;A\x07$ \x1b]133;B\x07false\r\n");
    /// marks.process(&mut parser, b"\x1b]133;C\x07\x1b]133;D;1\x07\x1b]133;A\x07$ ");
    /// let statuses: Vec<_> = marks.commands().map(|c| c.status()).collect();
    /// assert_eq!(statuses, [Some(CommandStatus::Failed(1)), None]);
    /// ```
    pub fn process(&mut self, parser: &mut vt100::Parser, bytes: &[u8]) {
        let mut from = 0;
        for (end, found) in self.scanner.feed(bytes) {
            match found {
                // A screen switch or an erase is parsed on its own, so the
                // lines before it are counted on the screen they went to.
                Found::Mode(start) | Found::Erase(_, start) => {
                    let start = start.max(from);
                    self.run(parser, bytes.get(from..start).unwrap_or_default());
                    parser.process(bytes.get(start..end).unwrap_or_default());
                    self.held(parser);
                }
                _ => self.run(parser, bytes.get(from..end).unwrap_or_default()),
            }
            self.note(parser, found);
            from = end;
        }
        self.run(parser, bytes.get(from..).unwrap_or_default());
    }

    /// Resize `parser`'s screen to `rows` x `cols`. Shrinking it pushes
    /// the rows above the cursor into the scrollback and growing it pulls
    /// them back, which moves every line; this keeps the count in step.
    pub fn resize(&mut self, parser: &mut vt100::Parser, rows: u16, cols: u16) {
        let screen = parser.screen();
        let alternate = screen.alternate_screen();
        let (old, _) = screen.size();
        let old = old.get();
        let (cursor, _) = screen.cursor_position();
        parser
            .screen_mut()
            .set_size(crate::nonzero(rows), crate::nonzero(cols));
        if alternate || rows == old {
            return;
        }
        // (`<=` is equivalent: equal sizes returned above.)
        if rows < old {
            // Rows are pushed only once the blank rows below the cursor are gone.
            let below = sub_or(
                usize::from(old),
                add_or(usize::from(cursor), 1, usize::MAX),
                0,
            );
            let shrink = sub_or(usize::from(old), usize::from(rows), 0);
            self.scrolled = add_or(self.scrolled, sub_or(shrink, below, 0), usize::MAX);
        } else {
            let grow = sub_or(usize::from(rows), usize::from(old), 0);
            self.scrolled = sub_or(self.scrolled, grow.min(self.scrolled), 0);
        }
        self.held(parser);
    }

    /// Forget every command (the terminal restarted); the line count stays,
    /// since the screen and scrollback do.
    pub fn forget(&mut self) {
        self.commands.clear();
    }

    /// The commands still on the screen or in the scrollback, oldest first.
    pub fn commands(&self) -> impl Iterator<Item = &Command> {
        self.commands.iter()
    }

    /// How many lines have scrolled off the top of the screen: the absolute
    /// line of the live screen's top row.
    #[must_use]
    pub fn scrolled(&self) -> usize {
        self.scrolled
    }

    /// The absolute line shown on view row `row` of `screen` (which may be
    /// scrolled back).
    #[must_use]
    pub fn line_of_row(&self, screen: &vt100::Screen, row: u16) -> usize {
        add_or(
            sub_or(self.scrolled, screen.scrollback(), 0),
            usize::from(row),
            usize::MAX,
        )
    }

    /// The cursor's place as (absolute line, column).
    #[must_use]
    pub fn cursor(&self, screen: &vt100::Screen) -> (usize, u16) {
        let (row, col) = screen.cursor_position();
        (add_or(self.scrolled, usize::from(row), usize::MAX), col)
    }

    /// Parse `bytes` and count the lines they scrolled off the screen.
    /// A piece is at most one byte fewer than the scrollback holds, so a
    /// small scrollback still counts every line a newline scrolls.
    fn run(&mut self, parser: &mut vt100::Parser, bytes: &[u8]) {
        let size = PIECE
            .min(sub_or(parser.screen().scrollback_capacity(), 1, 0))
            .max(1);
        for piece in bytes.chunks(size) {
            if parser.screen().alternate_screen() {
                parser.process(piece);
                continue;
            }
            let view = parser.screen().scrollback();
            let before = parser.screen().scrollback_len();
            // Scrolled back one line, `vt100` moves the view one line further
            // back for each line that scrolls off, up to what it holds.
            parser.screen_mut().set_scrollback(1);
            parser.process(piece);
            let probe = parser.screen().scrollback();
            let after = parser.screen().scrollback_len();
            let moved = if before > 0 {
                sub_or(probe, 1, 0)
            } else {
                after
            };
            self.scrolled = add_or(self.scrolled, moved, usize::MAX);
            let back = if view == 0 {
                0
            } else {
                add_or(view, moved, usize::MAX)
            };
            parser.screen_mut().set_scrollback(back);
            self.held(parser);
        }
    }

    /// Note the first line still held, and forget the commands above it.
    fn held(&mut self, parser: &vt100::Parser) {
        let screen = parser.screen();
        if screen.alternate_screen() {
            return;
        }
        self.oldest = sub_or(self.scrolled, screen.scrollback_len(), 0);
        while self
            .commands
            .front()
            .is_some_and(|c| c.end.map_or(c.prompt, |(line, _)| line) < self.oldest)
        {
            self.commands.pop_front();
        }
    }

    /// Act on what the scanner found, now that the parser has reached it.
    fn note(&mut self, parser: &vt100::Parser, found: Found) {
        let screen = parser.screen();
        // Marks are kept on the normal screen only, and need the scrollback
        // to count lines by.
        if screen.alternate_screen() || screen.scrollback_capacity() < MIN_SCROLLBACK {
            return;
        }
        let here = self.cursor(screen);
        let (line, _) = here;
        match found {
            Found::Mark(Mark::PromptStart) => {
                if let Some(last) = self.commands.back_mut()
                    && last.output.is_some()
                    && last.end.is_none()
                {
                    last.end = Some(here);
                }
                // A prompt drawn again on the same line replaces its mark.
                if self
                    .commands
                    .back()
                    .is_some_and(|c| c.prompt == line && c.output.is_none())
                {
                    self.commands.pop_back();
                }
                self.commands.push_back(Command::at(line));
                if self.commands.len() > MAX_COMMANDS {
                    self.commands.pop_front();
                }
            }
            Found::Mark(Mark::OutputStart) => {
                if let Some(last) = self.commands.back_mut()
                    && last.output.is_none()
                    && last.end.is_none()
                {
                    last.output = Some(here);
                }
            }
            Found::Mark(Mark::CommandEnd(code)) => {
                if let Some(last) = self.commands.back_mut()
                    && last.output.is_some()
                    && last.end.is_none()
                {
                    last.end = Some(here);
                    last.exit = code;
                }
            }
            // Erasing below the cursor, or the whole screen, takes the marks
            // on the erased lines with it.
            Found::Erase(0, _) => self.commands.retain(|c| c.prompt <= line),
            Found::Erase(2 | 3, _) => {
                let top = self.scrolled;
                self.commands.retain(|c| c.prompt < top);
            }
            Found::Reset => self.commands.clear(),
            Found::Mark(Mark::CommandStart) | Found::Erase(..) | Found::Mode(_) => {}
        }
    }
}

/// The text of absolute lines `first` to `last` (inclusive) that `parser`
/// still holds, a row continued by wrapping joined to the next, trailing
/// blanks trimmed; `scrolled` is [`ShellMarks::scrolled`]. The view is
/// left where it was.
#[must_use]
pub fn lines_text(
    parser: &mut vt100::Parser,
    scrolled: usize,
    first: usize,
    last: usize,
) -> String {
    let view = parser.screen().scrollback();
    let mut out = String::new();
    for line in first..=last {
        // The offset that shows `line` on the top row, or the row it is on
        // in the live screen.
        // (`<=` is equivalent: at `line == scrolled` both give offset 0, row 0.)
        let (offset, row) = if line < scrolled {
            (sub_or(scrolled, line, 0), 0)
        } else {
            (0, sub_or(line, scrolled, 0))
        };
        parser.screen_mut().set_scrollback(offset);
        let screen = parser.screen();
        let (rows, cols) = screen.size();
        let Ok(row) = u16::try_from(row) else { break };
        if screen.scrollback() != offset || row >= rows.get() {
            continue;
        }
        let text = screen.contents_between(row, 0, row, cols.get());
        if screen.row_wrapped(row) {
            out.push_str(&text);
        } else {
            out.push_str(text.trim_end());
            if line != last {
                out.push('\n');
            }
        }
    }
    parser.screen_mut().set_scrollback(view);
    out
}

#[cfg(test)]
mod tests;
