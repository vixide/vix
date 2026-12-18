//! Typing joins one undo step (T1025): one test per sealing rule.

use std::time::Duration;

use crate::actions::InsertText;
use crate::editor::Editor;

fn ed(text: &str) -> Editor {
    let mut e = Editor::new("text", text, Vec::new()).unwrap();
    e.set_cursor(e.code_ref().len_chars());
    e
}

fn typed(e: &mut Editor, text: &str) {
    for ch in text.chars() {
        e.apply(InsertText {
            text: ch.to_string(),
        });
    }
}

/// The text after each Undo, until nothing is left to undo.
fn undos(e: &mut Editor) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let before = e.code_ref().history().current();
        e.undo();
        if e.code_ref().history().current() == before {
            return out;
        }
        out.push(e.get_content());
    }
}

#[test]
fn a_word_is_one_step_and_a_space_ends_it() {
    let mut e = ed("");
    typed(&mut e, "hello world");
    assert_eq!(undos(&mut e), ["hello ", ""]);
    e.redo();
    e.redo();
    assert_eq!(e.get_content(), "hello world");
}

#[test]
fn a_newline_ends_a_word_too() {
    let mut e = ed("");
    typed(&mut e, "ab\ncd");
    assert_eq!(undos(&mut e), ["ab\n", ""]);
}

#[test]
fn a_caret_move_or_a_seal_starts_a_new_step() {
    let mut e = ed("");
    typed(&mut e, "abc");
    e.set_cursor(1);
    typed(&mut e, "x");
    assert_eq!(e.get_content(), "axbc");
    assert_eq!(undos(&mut e), ["abc", ""]);

    let mut e = ed("");
    typed(&mut e, "ab");
    e.code_mut().seal_undo_step();
    typed(&mut e, "cd");
    assert_eq!(undos(&mut e), ["ab", ""]);
}

#[test]
fn backspace_runs_join_and_turning_from_typing_seals() {
    let mut e = ed("");
    typed(&mut e, "abc");
    e.backspace();
    e.backspace();
    assert_eq!(e.get_content(), "a");
    assert_eq!(undos(&mut e), ["abc", ""]);
}

#[test]
fn other_edits_and_undo_seal() {
    let mut e = ed("");
    typed(&mut e, "ab");
    e.apply(InsertText { text: "XY".into() });
    typed(&mut e, "cd");
    assert_eq!(undos(&mut e), ["abXY", "ab", ""]);

    let mut e = ed("");
    typed(&mut e, "ab");
    e.undo();
    typed(&mut e, "c");
    typed(&mut e, "d");
    assert_eq!(e.get_content(), "cd");
    assert_eq!(undos(&mut e), [""]);
}

#[test]
fn a_pause_seals_and_zero_turns_joining_off() {
    let mut e = ed("");
    e.code_mut().set_undo_pause(Duration::from_millis(1));
    typed(&mut e, "a");
    std::thread::sleep(Duration::from_millis(20));
    typed(&mut e, "b");
    assert_eq!(undos(&mut e), ["a", ""]);

    let mut e = ed("");
    e.code_mut().set_undo_pause(Duration::ZERO);
    typed(&mut e, "abc");
    assert_eq!(undos(&mut e), ["ab", "a", ""]);
}

#[test]
fn the_thread_default_pause_applies_unless_a_buffer_has_its_own() {
    crate::code::set_default_undo_pause(Duration::ZERO);
    let mut e = ed("");
    typed(&mut e, "ab");
    assert_eq!(undos(&mut e), ["a", ""]);
    let mut e = ed("");
    e.code_mut().set_undo_pause(Duration::from_secs(60));
    typed(&mut e, "ab");
    assert_eq!(undos(&mut e), [""]);
    crate::code::set_default_undo_pause(Duration::from_secs(1));
}

#[test]
fn the_vi_squash_still_folds_a_whole_session() {
    let mut e = ed("x");
    let seq = e.code_ref().history().current();
    typed(&mut e, "ab cd");
    assert!(e.code_mut().squash_history_since(seq));
    assert_eq!(undos(&mut e), ["x"]);
}

#[test]
fn several_carets_join_too() {
    let mut e = ed("a\nb\nc");
    e.set_cursor(1);
    e.add_caret_below();
    e.add_caret_below();
    for ch in "xy z".chars() {
        e.multi_insert(&ch.to_string());
    }
    assert_eq!(e.get_content(), "axy z\nbxy z\ncxy z");
    let start = {
        let mut probe = ed("a\nb\nc");
        probe.set_cursor(1);
        probe.add_caret_below();
        probe.add_caret_below();
        probe.caret_anchors()
    };
    assert_eq!(undos(&mut e), ["axy \nbxy \ncxy ", "a\nb\nc"]);
    assert_eq!(e.caret_anchors(), start, "the carets come back too");
}

#[test]
fn a_restored_history_seals() {
    let mut e = ed("");
    typed(&mut e, "ab");
    let h = e.code_ref().history().clone();
    e.code_mut().set_history(h);
    typed(&mut e, "c");
    assert_eq!(undos(&mut e), ["ab", ""]);
}
