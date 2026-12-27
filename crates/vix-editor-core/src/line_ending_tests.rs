//! T1123: a CRLF file stays CRLF. New line breaks (Enter, a paste, a copied
//! line) use the buffer's ending, the cursor never sits between a `\r` and its
//! `\n`, and existing bytes are not converted.

use crate::editor::Editor;
use ratatui_core::layout::Rect;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn ed(text: &str, cursor: usize) -> Editor {
    let mut e = Editor::new("text", text, Vec::new()).unwrap();
    e.set_cursor(cursor);
    e
}

fn key(e: &mut Editor, code: KeyCode) {
    let area = Rect::new(0, 0, 80, 24);
    e.input(KeyEvent::new(code, KeyModifiers::NONE), &area)
        .unwrap();
}

#[test]
fn enter_and_typing_at_the_end_of_a_line_keep_crlf() {
    let mut e = ed("ab\r\ncd\r\n", 0);
    e.end_of_line();
    key(&mut e, KeyCode::Char('!'));
    assert_eq!(e.get_content(), "ab!\r\ncd\r\n");
    key(&mut e, KeyCode::Enter);
    assert_eq!(e.get_content(), "ab!\r\n\r\ncd\r\n");
    assert_eq!(e.get_cursor(), 5, "the start of the new line");
}

#[test]
fn a_paste_uses_the_buffers_ending() {
    let mut e = ed("a\r\nb", 0);
    e.paste_text("x\ny\rz\r\n");
    assert_eq!(e.get_content(), "x\r\ny\r\nz\r\na\r\nb");
    let mut e = ed("a\nb", 0);
    e.paste_text("x\r\ny\r\n");
    assert_eq!(e.get_content(), "x\ny\na\nb");
    // A buffer with no line break yet takes what the paste brings.
    let mut e = ed("", 0);
    e.paste_text("x\r\ny");
    assert_eq!(e.get_content(), "x\r\ny");
}

#[test]
fn every_caret_gets_the_buffers_ending() {
    let mut e = ed("ab\r\ncd\r\n", 1);
    e.add_caret_below();
    key(&mut e, KeyCode::Enter);
    assert_eq!(e.get_content(), "a\r\nb\r\nc\r\nd\r\n");
}

#[test]
fn a_duplicated_last_line_gets_the_buffers_ending() {
    let mut e = ed("a\r\nb", 3);
    e.duplicate_line();
    assert_eq!(e.get_content(), "a\r\nb\r\nb");
    assert_eq!(e.get_cursor(), 6, "the same column in the copy");
}

#[test]
fn moving_the_last_line_keeps_crlf() {
    let mut e = ed("a\r\nb", 0);
    e.move_line_down();
    assert_eq!(e.get_content(), "b\r\na");
    let mut e = ed("b\r\na", 0);
    e.sort_lines();
    assert_eq!(e.get_content(), "a\r\nb");
    let mut e = ed("a\r\n\r\nb\r\n", 0);
    e.join_lines();
    assert_eq!(e.get_content(), "a\r\nb\r\n");
    let mut e = ed("a\r\nb\r\nc\r\n", 0);
    e.set_selection_range(0, 7);
    e.join_lines();
    assert_eq!(e.get_content(), "a b c\r\n");
    let mut e = ed("a  \r\nb\r\n", 0);
    e.trim_trailing_whitespace();
    assert_eq!(e.get_content(), "a\r\nb\r\n", "trimming keeps the ends");
}

#[test]
fn the_cursor_steps_over_a_crlf_as_one() {
    let mut e = ed("ab\r\ncd", 2);
    key(&mut e, KeyCode::Right);
    assert_eq!(e.get_cursor(), 4);
    key(&mut e, KeyCode::Left);
    assert_eq!(e.get_cursor(), 2);
    e.set_cursor(3);
    assert_eq!(e.get_cursor(), 2, "never between the two");
    e.word_right();
    e.word_right();
    assert_eq!(e.get_cursor(), 6, "word motion is not stuck at the break");
}

#[test]
fn deleting_a_break_takes_both_characters() {
    let mut e = ed("ab\r\ncd", 4);
    key(&mut e, KeyCode::Backspace);
    assert_eq!(e.get_content(), "abcd");
    let mut e = ed("ab\r\ncd", 2);
    e.delete();
    assert_eq!(e.get_content(), "abcd");
    let mut e = ed("ab\r\ncd", 2);
    e.cut_to_line_end();
    assert_eq!(e.get_content(), "abcd");
}

#[test]
fn a_mixed_buffer_keeps_its_bytes_and_takes_the_majority() {
    let mut e = ed("a\r\nb\r\nc\nd", 0);
    e.end_of_line();
    key(&mut e, KeyCode::Enter);
    assert_eq!(e.get_content(), "a\r\n\r\nb\r\nc\nd");
}
