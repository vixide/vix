//! Edge cases a mutation pass (`cargo mutants`) found untested: the
//! Conflict list keeping its selection after a refresh, the count of
//! conflicts left, and "accept both" when their side is empty.

use crate::merge::{Choice, Chunk, Kind, MergeEditor};

const TWO: &str =
    "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x\nmid\n<<<<<<< HEAD\nc\n=======\nd\n>>>>>>> x\n";

#[test]
fn a_refresh_keeps_the_selection_when_it_is_still_in_range() {
    let mut list = crate::List::new(crate::find_all(TWO));
    list.selected = 1;
    list.refresh(TWO);
    assert_eq!(list.selected, 1);
    list.refresh("no conflicts\n");
    assert_eq!(list.selected, 0);
}

fn chunk(kind: Kind, base: &str, ours: &str, theirs: &str) -> Chunk {
    Chunk {
        kind,
        base: base.into(),
        ours: ours.into(),
        theirs: theirs.into(),
    }
}

#[test]
fn conflicts_left_counts_every_undecided_conflict() {
    let chunks = vec![
        chunk(Kind::Conflict, "x\n", "a\n", "b\n"),
        chunk(Kind::Stable, "s\n", "s\n", "s\n"),
        chunk(Kind::Conflict, "y\n", "c\n", "d\n"),
    ];
    let mut m = MergeEditor::new("f".into(), chunks, true);
    assert_eq!(m.conflicts_left(), 2);
    assert!(m.accept(Choice::Yours));
    assert!(m.next_change(), "on to the second conflict");
    assert!(m.accept(Choice::Theirs));
    assert_eq!(m.conflicts_left(), 0);
}

#[test]
fn accepting_both_with_an_empty_side_keeps_ours_as_it_is() {
    // Theirs deleted the chunk; ours, without a final newline, is kept unchanged.
    let chunks = vec![chunk(Kind::Conflict, "x", "a", "")];
    let mut m = MergeEditor::new("f".into(), chunks, true);
    assert!(m.accept(Choice::Both));
    assert_eq!(m.result_of(0), "a");
}
