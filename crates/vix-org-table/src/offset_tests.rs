//! Every command on a table below other text does what it does at the top of
//! the buffer, one line further down: a mutation pass found the
//! `line - first` offsets untested, every other test's table being on line 0.

use super::*;

const TABLE: &str = "|a|bb|c|\n|-+-+-|\n|d|e|f|\n|g|h|i|";

fn below(s: &str) -> String {
    format!("intro\n{s}")
}

/// Run `f` at `line` of the table at the top and below an intro line.
fn both<T>(line: usize, f: impl Fn(&str, usize) -> T) -> (T, T) {
    (f(TABLE, line), f(&below(TABLE), line + 1))
}

#[test]
fn moves_that_return_a_line_and_column_shift_by_one_line() {
    type Op = fn(&str, usize, usize) -> Option<(String, usize, usize)>;
    let ops: [(&str, Op); 7] = [
        ("next_field", next_field),
        ("previous_field", previous_field),
        ("next_row", next_row),
        ("move_cell_up", move_cell_up),
        ("move_cell_down", move_cell_down),
        ("move_cell_left", move_cell_left),
        ("move_cell_right", move_cell_right),
    ];
    for (name, op) in ops {
        for line in [2, 3] {
            let (top, low) = both(line, |t, l| op(t, l, 3));
            // The last row has no cell below it: both are none then.
            let shifted = top.map(|(t, l, c)| (below(&t), l + 1, c));
            assert_eq!(low, shifted, "{name} at {line}");
        }
    }
}

#[test]
fn edits_that_return_text_shift_by_one_line() {
    type Op = fn(&str, usize) -> Option<String>;
    let ops: [(&str, Op); 4] = [
        ("blank_field", |t, l| blank_field(t, l, 3)),
        ("kill_row", kill_row),
        ("insert_hline", |t, l| insert_hline(t, l, true)),
        ("transpose", transpose),
    ];
    for (name, op) in ops {
        let (top, low) = both(2, op);
        assert_eq!(low, top.map(|t| below(&t)), "{name}");
    }
}

#[test]
fn row_edits_return_the_shifted_line() {
    type Op = fn(&str, usize) -> Option<(String, usize)>;
    let ops: [(&str, Op); 5] = [
        ("insert_row", |t, l| insert_row(t, l, true)),
        ("move_row_up", move_row_up),
        ("move_row_down", move_row_down),
        ("hline_and_move", hline_and_move),
        ("insert_row above", |t, l| insert_row(t, l, false)),
    ];
    for (name, op) in ops {
        let (top, low) = both(2, op);
        let top = top.unwrap_or_else(|| panic!("{name}"));
        assert_eq!(low, Some((below(&top.0), top.1 + 1)), "{name}");
    }
}

#[test]
fn column_edits_keep_their_column() {
    type Op = fn(&str, usize, usize) -> Option<(String, usize)>;
    let ops: [(&str, Op); 4] = [
        ("insert_column", insert_column),
        ("delete_column", delete_column),
        ("move_column_left", move_column_left),
        ("move_column_right", move_column_right),
    ];
    for (name, op) in ops {
        let (top, low) = both(2, |t, l| op(t, l, 3));
        let top = top.unwrap_or_else(|| panic!("{name}"));
        assert_eq!(low, Some((below(&top.0), top.1)), "{name}");
    }
}

#[test]
fn copy_down_and_rectangles_shift_by_one_line() {
    let (top, low) = both(2, |t, l| copy_down(t, l, 1, true));
    let top = top.expect("copy_down");
    assert_eq!(low, Some((below(&top.0), top.1 + 1, top.2)));
    let (cut_top, rect) = cut_rectangle(TABLE, (2, 0), (3, 1));
    let (cut_low, rect_low) = cut_rectangle(&below(TABLE), (3, 0), (4, 1));
    assert_eq!((cut_low, &rect_low), (below(&cut_top), &rect));
    let pasted = paste_rectangle(TABLE, 2, 1, &rect);
    assert_eq!(paste_rectangle(&below(TABLE), 3, 1, &rect), below(&pasted));
}

/// A zero-padded value keeps its width, a negative one does not.
/// (Equivalent: `s.len() > 1` to `>=` and its `&&` to `||`, since a value
/// with no leading zero prints at its own width anyway; and the `<`/`>` to
/// `<=`/`>=` digit-run guards, an empty run failing to parse.)
#[test]
fn increments_pad_only_unsigned_zero_led_values() {
    assert_eq!(increment_value("07"), "08");
    assert_eq!(increment_value("-07"), "-6");
    assert_eq!(increment_value("a9"), "a10");
    assert_eq!(increment_value("9a"), "10a");
}

#[test]
fn parse_clamps_a_last_line_past_the_text() {
    assert_eq!(parse(TABLE, 0, 99).rows.len(), 4);
}

#[test]
fn field_positions_clamp_and_count_delimiters_exactly() {
    assert_eq!(
        field_index_at("|a|b|", 2),
        0,
        "on the second pipe: still the first field"
    );
    assert_eq!(field_index_at("|a|b|", 3), 1);
    assert_eq!(
        field_index_at("|a|b|", 99),
        1,
        "past the end: the last field"
    );
}

#[test]
fn previous_field_steps_back_in_the_row_then_to_the_row_above() {
    let in_row = previous_field(TABLE, 3, 3).expect("a field before");
    assert_eq!(in_row.1, 3, "same row");
    let wrapped = previous_field(TABLE, 3, 1).expect("the row above");
    assert_eq!(wrapped.1, 2, "the data row above, past the hline");
}

#[test]
fn deleting_a_column_a_short_row_lacks_leaves_that_row() {
    assert!(delete_column("|a|b|c|\n|d|e|", 0, 5).is_some());
}

/// (Equivalent: `move_column`'s `cells.len() < needed` as `<=`, a resize to
/// the same length; and `cut_rectangle`'s `||` as `&&`, a row past the
/// table not being in it either way.)
#[test]
fn a_paste_that_fits_adds_no_rows() {
    let pasted = paste_rectangle(TABLE, 3, 1, &[vec!["x".to_string()]]);
    assert_eq!(pasted.lines().count(), 4);
}
