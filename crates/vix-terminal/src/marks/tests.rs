//! Unit tests for the OSC 133 marks (T1038), fed recorded shell sessions
//! and hand-made byte streams.

use super::*;

/// zsh 5.9 with Vix's integration, `PS1='%% '`, 80 columns: `echo hello`,
/// `false`, `printf 'a\nb\nc\n'`, then `exit` typed (not yet run).
const ZSH: &[u8] = include_bytes!("../../tests/fixtures/osc133/zsh.bin");
/// bash 5 with Vix's integration (marks from `PS0`), the same commands; `exit`
/// runs and prints `exit`.
const BASH5: &[u8] = include_bytes!("../../tests/fixtures/osc133/bash5.bin");
/// bash 3.2 (macOS's `/bin/bash`; marks from the DEBUG trap), the same.
const BASH3: &[u8] = include_bytes!("../../tests/fixtures/osc133/bash3.bin");
/// fish 4.9 with its own marks (Vix's script adds none to fish 4) and
/// `fish_prompt` printing `$ `, the same commands, `exit` typed; recorded in a
/// terminal that answers its queries ([`crate::Queries`]), host and home
/// replaced by `host` and `/home/user`.
const FISH4: &[u8] = include_bytes!("../../tests/fixtures/osc133/fish4.bin");

fn parser(rows: u16, cols: u16, scrollback: usize) -> vt100::Parser {
    vt100::Parser::new(crate::nonzero(rows), crate::nonzero(cols), scrollback)
}

/// Feed `bytes` in chunks of `chunk` bytes.
fn feed(rows: u16, scrollback: usize, bytes: &[u8], chunk: usize) -> (vt100::Parser, ShellMarks) {
    let mut p = parser(rows, 80, scrollback);
    let mut marks = ShellMarks::default();
    for piece in bytes.chunks(chunk) {
        marks.process(&mut p, piece);
    }
    (p, marks)
}

fn statuses(marks: &ShellMarks) -> Vec<Option<CommandStatus>> {
    marks.commands().map(Command::status).collect()
}

/// The text of each command's output, `None` for none.
fn outputs(p: &mut vt100::Parser, marks: &ShellMarks) -> Vec<Option<String>> {
    let now = marks.cursor(p.screen());
    let scrolled = marks.scrolled();
    marks
        .commands()
        .map(|c| {
            c.output_lines(now)
                .map(|(first, last)| lines_text(p, scrolled, first, last))
        })
        .collect()
}

#[test]
fn recorded_sessions_mark_each_command_and_its_output() {
    use CommandStatus::{Failed, Running, Succeeded};
    for (name, bytes, last) in [
        ("zsh", ZSH, None),
        ("bash5", BASH5, Some(Running)),
        ("bash3", BASH3, Some(Running)),
        ("fish4", FISH4, None),
    ] {
        let (mut p, marks) = feed(24, 100, bytes, bytes.len());
        assert_eq!(
            statuses(&marks),
            [Some(Succeeded), Some(Failed(1)), Some(Succeeded), last],
            "{name}"
        );
        let out = outputs(&mut p, &marks);
        assert_eq!(
            out.first().cloned().flatten().as_deref(),
            Some("hello"),
            "{name}"
        );
        assert_eq!(
            out.get(1).cloned().flatten(),
            None,
            "{name}: false prints nothing"
        );
        assert_eq!(
            out.get(2).cloned().flatten().as_deref(),
            Some("a\nb\nc"),
            "{name}"
        );
        // Each prompt is on the line its text is on.
        for c in marks.commands() {
            let row = u16::try_from(c.prompt).unwrap();
            let text = p.screen().contents_between(row, 0, row, 80);
            assert!(
                text.starts_with('%') || text.starts_with('$'),
                "{name}: {text:?}"
            );
        }
    }
}

#[test]
fn marks_split_across_reads_and_scrolled_off_the_screen_land_on_the_same_lines() {
    for bytes in [ZSH, BASH5, BASH3, FISH4] {
        let (mut tall, whole) = feed(24, 100, bytes, bytes.len());
        let want: Vec<Command> = whole.commands().copied().collect();
        let want_out = outputs(&mut tall, &whole);
        for (rows, chunk) in [(24, 1), (24, 7), (3, bytes.len()), (3, 1), (2, 5)] {
            let (mut p, marks) = feed(rows, 100, bytes, chunk);
            let got: Vec<Command> = marks.commands().copied().collect();
            assert_eq!(got, want, "{rows} rows, chunks of {chunk}");
            assert_eq!(
                outputs(&mut p, &marks),
                want_out,
                "{rows} rows, chunks of {chunk}"
            );
        }
    }
}

#[test]
fn either_terminator_and_extra_parameters_are_read() {
    // Fish 4 prints its own marks, ended by ESC \ and with parameters.
    let mut p = parser(5, 20, 50);
    let mut marks = ShellMarks::default();
    marks.process(
        &mut p,
        b"\x1b]133;A;click_events=1\x1b\\> \x1b]133;B\x1b\\ls\r\n\x1b]133;C;cmdline_url=ls\x1b\\x\r\n\x1b]133;D;0\x1b\\\x1b]133;A\x07> ",
    );
    assert_eq!(statuses(&marks), [Some(CommandStatus::Succeeded), None]);
    assert_eq!(
        outputs(&mut p, &marks)
            .first()
            .cloned()
            .flatten()
            .as_deref(),
        Some("x")
    );
}

#[test]
fn a_command_ends_without_a_code_or_with_the_next_prompt() {
    let mut p = parser(5, 20, 50);
    let mut marks = ShellMarks::default();
    // D without a code; then a command the next prompt ends; then one running.
    marks.process(&mut p, b"\x1b]133;A\x07$ a\r\n\x1b]133;C\x07\x1b]133;D\x07");
    marks.process(&mut p, b"\x1b]133;A\x07$ b\r\n\x1b]133;C\x07out\r\n");
    marks.process(&mut p, b"\x1b]133;A\x07$ c\r\n\x1b]133;C\x07");
    assert_eq!(
        statuses(&marks),
        [
            Some(CommandStatus::Finished),
            Some(CommandStatus::Finished),
            Some(CommandStatus::Running),
        ]
    );
    // The first D ends the running command; a second changes nothing.
    marks.process(&mut p, b"\x1b]133;D;3\x07\x1b]133;D;4\x07");
    assert_eq!(
        statuses(&marks).last(),
        Some(&Some(CommandStatus::Failed(3)))
    );
}

#[test]
fn a_prompt_drawn_again_on_its_line_is_one_prompt() {
    let mut p = parser(5, 20, 50);
    let mut marks = ShellMarks::default();
    marks.process(&mut p, b"\x1b]133;A\x07$ \r\x1b[K\x1b]133;A\x07$ ");
    assert_eq!(marks.commands().count(), 1);
    // Not other OSC sequences, or a long one.
    let mut long = b"\x1b]133;A".to_vec();
    long.extend([b'x'; 100]);
    long.push(0x07);
    marks.process(&mut p, b"\r\n\x1b]0;title\x07\x1b]1330;A\x07");
    marks.process(&mut p, &long);
    assert_eq!(marks.commands().count(), 1);
}

#[test]
fn erasing_the_screen_or_resetting_takes_the_marks_with_it() {
    let mut p = parser(5, 20, 50);
    let mut marks = ShellMarks::default();
    marks.process(
        &mut p,
        b"\x1b]133;A\x07$ a\r\n\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07$ ",
    );
    assert_eq!(marks.commands().count(), 2);
    // `clear`: home and erase the screen; only marks above it would stay.
    marks.process(&mut p, b"\x1b[H\x1b[2J\x1b]133;A\x07$ ");
    assert_eq!(marks.commands().count(), 1);
    // Erase below the cursor takes the marks below it.
    marks.process(&mut p, b"\r\n\r\n\x1b]133;A\x07$ \x1b[1;1H\x1b[J");
    assert_eq!(marks.commands().count(), 1);
    marks.process(&mut p, b"\x1bc");
    assert_eq!(marks.commands().count(), 0);
}

#[test]
fn the_alternate_screen_neither_marks_nor_moves_lines() {
    let mut p = parser(3, 20, 50);
    let mut marks = ShellMarks::default();
    marks.process(&mut p, b"\x1b]133;A\x07$ vim\r\n\x1b]133;C\x07");
    let before = marks.scrolled();
    marks.process(&mut p, b"\x1b[?1049h");
    marks.process(&mut p, b"1\r\n2\r\n3\r\n4\r\n5\r\n\x1b]133;A\x07");
    marks.process(&mut p, b"\x1b[?1049l\x1b]133;D;0\x07");
    assert_eq!(marks.scrolled(), before);
    assert_eq!(statuses(&marks), [Some(CommandStatus::Succeeded)]);
}

#[test]
fn commands_the_scrollback_no_longer_holds_are_forgotten() {
    let mut p = parser(3, 20, 4);
    let mut marks = ShellMarks::default();
    marks.process(
        &mut p,
        b"\x1b]133;A\x07$ a\r\n\x1b]133;C\x07x\r\n\x1b]133;D;0\x07",
    );
    marks.process(&mut p, b"\x1b]133;A\x07$ b\r\n\x1b]133;C\x07");
    assert_eq!(marks.commands().count(), 2);
    for _ in 0..10 {
        marks.process(&mut p, b"line\r\n");
    }
    // Both prompts scrolled out of the 4-line scrollback: the commands go,
    // the one still running too.
    assert_eq!(marks.commands().count(), 0);
    assert_eq!(marks.scrolled(), 11);
    // No scrollback (or one line), no marks: lines cannot be counted.
    for scrollback in [0, 1] {
        let mut none = parser(3, 20, scrollback);
        let mut marks = ShellMarks::default();
        marks.process(&mut none, b"\x1b]133;A\x07$ ");
        assert_eq!(marks.commands().count(), 0);
    }
    // A small one still counts every line, however many come in one read.
    let mut small = parser(3, 20, 2);
    let mut marks = ShellMarks::default();
    marks.process(&mut small, b"\x1b]133;A\x07$ \r\n\n\n\n\n\n\n\n");
    assert_eq!(marks.scrolled(), 6);
}

#[test]
fn at_most_max_commands_are_kept() {
    let mut p = parser(3, 20, 5000);
    let mut marks = ShellMarks::default();
    for _ in 0..MAX_COMMANDS + 5 {
        marks.process(&mut p, b"\x1b]133;A\x07$ \r\n");
    }
    assert_eq!(marks.commands().count(), MAX_COMMANDS);
}

#[test]
fn a_view_scrolled_back_stays_on_its_lines_as_output_arrives() {
    let mut p = parser(3, 20, 50);
    let mut marks = ShellMarks::default();
    for n in 0..10 {
        marks.process(&mut p, format!("{n}\r\n").as_bytes());
    }
    p.screen_mut().set_scrollback(2);
    let top = p.screen().contents_between(0, 0, 0, 20);
    marks.process(&mut p, b"a\r\nb\r\nc\r\n");
    assert_eq!(p.screen().scrollback(), 5);
    assert_eq!(p.screen().contents_between(0, 0, 0, 20), top);
    assert_eq!(marks.scrolled(), 11);
    // A view on the live screen stays there.
    p.screen_mut().set_scrollback(0);
    marks.process(&mut p, b"d\r\n");
    assert_eq!(p.screen().scrollback(), 0);
}

#[test]
fn resizing_keeps_each_line_where_it_is() {
    let mut p = parser(6, 20, 50);
    let mut marks = ShellMarks::default();
    marks.process(
        &mut p,
        b"0\r\n1\r\n2\r\n\x1b]133;A\x07$ cmd\r\n\x1b]133;C\x07out\r\n4",
    );
    let prompt = marks.commands().next().unwrap().prompt;
    for (rows, cols) in [(3, 20), (2, 30), (8, 20), (6, 20)] {
        marks.resize(&mut p, rows, cols);
        let text = lines_text(&mut p, marks.scrolled(), prompt, prompt);
        assert!(text.starts_with("$ cmd"), "{rows}x{cols}: {text:?}");
        let (first, last) = marks
            .commands()
            .next()
            .unwrap()
            .output_lines(marks.cursor(p.screen()))
            .unwrap();
        assert_eq!(
            lines_text(&mut p, marks.scrolled(), first, last),
            "out\n4",
            "{rows}x{cols}"
        );
    }
}

#[test]
fn wrapped_rows_are_one_line_of_output() {
    let mut p = parser(5, 4, 50);
    let mut marks = ShellMarks::default();
    marks.process(
        &mut p,
        b"\x1b]133;A\x07$\r\n\x1b]133;C\x07abcdefg\r\nh\r\n\x1b]133;D;0\x07",
    );
    let out = outputs(&mut p, &marks);
    assert_eq!(
        out.first().cloned().flatten().as_deref(),
        Some("abcdefg\nh")
    );
}

/// What a fresh scanner finds in `bytes`, without the offsets.
fn scan(bytes: &[u8]) -> Vec<Found> {
    Scanner::default()
        .feed(bytes)
        .into_iter()
        .map(|(_, f)| f)
        .collect()
}

/// An OSC 133 body padded with `;x…` to `len` bytes.
fn padded_mark(len: usize) -> Vec<u8> {
    let mut body = b"133;A;".to_vec();
    body.resize(len, b'x');
    let mut bytes = b"\x1b]".to_vec();
    bytes.extend(body);
    bytes.push(0x07);
    bytes
}

#[test]
fn an_osc_body_of_up_to_64_bytes_is_read_and_a_longer_one_is_not_a_mark() {
    assert_eq!(
        scan(&padded_mark(OSC_KEEP)),
        [Found::Mark(Mark::PromptStart)]
    );
    assert_eq!(scan(&padded_mark(OSC_KEEP + 1)), Vec::<Found>::new());
    assert_eq!(scan(&padded_mark(200)), Vec::<Found>::new());
}

#[test]
fn every_mark_letter_is_read() {
    assert_eq!(
        scan(b"\x1b]133;A\x07\x1b]133;B\x07\x1b]133;C\x07\x1b]133;D;2\x07\x1b]133;D\x07\x1b]133;Z\x07"),
        [
            Found::Mark(Mark::PromptStart),
            Found::Mark(Mark::CommandStart),
            Found::Mark(Mark::OutputStart),
            Found::Mark(Mark::CommandEnd(Some(2))),
            Found::Mark(Mark::CommandEnd(None)),
        ]
    );
}

#[test]
fn a_second_escape_starts_the_sequence_again() {
    assert_eq!(Scanner::default().feed(b"\x1b\x1bc"), [(3, Found::Reset)]);
    assert_eq!(scan(b"\x1b[1\x1bc"), [Found::Reset], "an ESC inside a CSI");
}

#[test]
fn private_modes_need_the_question_mark_first() {
    assert_eq!(scan(b"\x1b[?1049h"), [Found::Mode(0)]);
    assert_eq!(
        scan(b"\x1b[1?h"),
        Vec::<Found>::new(),
        "a ? after a digit is not private"
    );
}

#[test]
fn only_a_plain_one_number_erase_is_an_erase() {
    assert_eq!(scan(b"\x1b[2J"), [Found::Erase(2, 0)]);
    assert!(scan(b"\x1b[2;3J").is_empty(), "several parameters");
    assert_eq!(
        scan(b"\x1b[1m"),
        Vec::<Found>::new(),
        "a colour is no erase"
    );
    assert_eq!(
        scan(b"\x1b[\x182J"),
        Vec::<Found>::new(),
        "CAN cancels the sequence"
    );
}

#[test]
fn the_least_scrollback_keeps_marks_and_forget_drops_them() {
    let (_, mut marks) = feed(24, MIN_SCROLLBACK, ZSH, 4096);
    assert!(
        marks.commands().count() > 0,
        "two lines of scrollback are enough"
    );
    marks.forget();
    assert_eq!(marks.commands().count(), 0);
    let (_, none) = feed(24, MIN_SCROLLBACK - 1, ZSH, 4096);
    assert_eq!(none.commands().count(), 0);
}

#[test]
fn resizing_the_alternate_screen_counts_no_scrolled_lines() {
    let mut p = parser(10, 80, 100);
    let mut marks = ShellMarks::default();
    marks.process(&mut p, b"\x1b[?1049h\x1b[10;1H");
    marks.resize(&mut p, 4, 80);
    assert_eq!(marks.scrolled(), 0);
}

#[test]
fn lines_past_the_screen_are_left_out() {
    let mut p = parser(5, 80, 100);
    p.process(b"a\r\nb\r\nc\r\nd\r\ne");
    assert_eq!(lines_text(&mut p, 0, 0, 6), "a\nb\nc\nd\ne\n");
    assert_eq!(lines_text(&mut p, 0, 0, 4), "a\nb\nc\nd\ne");
}
