//! Tests for the dormant first parse (T1039).

use super::Code;
use ropey::Rope;

const RUST: &str = "fn main() {\n    let x = 1;\n}\n";

#[test]
fn a_dormant_buffer_has_no_tree_until_woken() {
    let mut code = Code::from_rope_dormant(Rope::from_str(RUST), "rust", None).unwrap();
    assert!(code.is_dormant());
    assert!(code.tree.is_none(), "no parse before the wake");
    assert!(code.wake());
    assert!(!code.is_dormant());
    assert!(code.tree.is_some(), "a small buffer parses on the wake");
    assert!(!code.wake(), "a second wake does nothing");
}

#[test]
fn edits_while_dormant_parse_nothing_and_the_wake_parses_the_edited_text() {
    let mut code = Code::from_rope_dormant(Rope::from_str(RUST), "rust", None).unwrap();
    code.insert(0, "// head\n");
    code.commit();
    assert!(code.tree.is_none(), "an edit does not wake it");
    assert!(code.is_dormant());
    code.wake();
    let tree = code.tree.as_ref().unwrap();
    assert_eq!(
        tree.root_node().end_byte(),
        code.content.len_bytes(),
        "the tree covers the edited text"
    );
    assert!(!tree.root_node().has_error());
}

#[test]
fn an_ordinary_buffer_is_never_dormant() {
    let mut code = Code::from_rope(Rope::from_str(RUST), "rust", None).unwrap();
    assert!(!code.is_dormant());
    assert!(code.tree.is_some());
    assert!(!code.wake());
}

#[test]
fn plain_text_dormant_or_not_is_the_same() {
    let mut code = Code::from_rope_dormant(Rope::from_str("words"), "text", None).unwrap();
    assert!(!code.is_dormant(), "no grammar, nothing to wait for");
    assert!(!code.wake());
}

#[test]
fn undo_and_redo_work_while_dormant() {
    let mut code = Code::from_rope_dormant(Rope::from_str(RUST), "rust", None).unwrap();
    code.insert(0, "x");
    code.commit();
    code.undo();
    assert_eq!(code.content.to_string(), RUST);
    code.redo();
    assert_eq!(code.content.to_string(), format!("x{RUST}"));
    assert!(code.is_dormant());
}
