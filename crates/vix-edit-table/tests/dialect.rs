//! T1120: the table editor saves what it opened. Delimiter, byte order mark,
//! line ending, final newline and quoting come back as they were, and a save
//! of an unchanged grid is the input, byte for byte.

use proptest::prelude::*;
use vix_edit_table::Grid;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn press(g: &mut Grid, code: KeyCode) {
    g.handle_key(KeyEvent::new(code, KeyModifiers::NONE), 10);
}

/// Replace the cell at shown row `row`, column `col`, by typing `text`.
fn set_cell(g: &mut Grid, row: usize, col: usize, text: &str) {
    press(g, KeyCode::Home);
    for _ in 0..row {
        press(g, KeyCode::Down);
    }
    for _ in 0..col {
        press(g, KeyCode::Right);
    }
    press(g, KeyCode::Enter);
    while !g.edit_buffer().is_empty() {
        press(g, KeyCode::Backspace);
    }
    for c in text.chars() {
        press(g, KeyCode::Char(c));
    }
    press(g, KeyCode::Enter);
}

#[test]
fn an_unchanged_grid_is_written_back_byte_for_byte() {
    for text in [
        "a,b\n-5,+1\n",
        "a,b\r\n1,2\r\n",
        "a;b\n1,5;2\n",
        "a|b\n1|2\n",
        "a\tb\n1\t2\n",
        "\"a\",\"b\"\n\"1\",2\n",
        "\u{feff}a,b\n1,2\n",
        "a,b\n1,2",
        "a,b,c\n1\n\n2,3\n",
        "a,b\n\"x\ny\",\"say \"\"hi\"\"\"\n",
        "a,b\r\n1,2\n",
        "a,b\r1,2\r",
        "=SUM(A1),@x\n",
        "",
        "\n",
    ] {
        let g = Grid::from_text(text, false);
        assert_eq!(g.to_text(), text, "{text:?}");
    }
    for text in ["x\ty\r\n1\t\r\n", "x\ty", "\"q\ttab\n"] {
        assert_eq!(Grid::from_text(text, true).to_text(), text, "{text:?}");
    }
}

#[test]
fn delimiters_are_detected() {
    for (text, delim) in [
        ("a;b;c\n1,5;2;3\n", "semicolon"),
        ("a|b|c\n1|2|3\n", "pipe"),
        ("a\tb\tc\n1\t2\t3\n", "tab"),
        ("a,b,c\n1,2,3\n", "comma"),
    ] {
        let g = Grid::from_text(text, false);
        assert_eq!(g.col_count(), 3, "{delim}");
    }
    let g = Grid::from_text("a;b\n1,5;2\n", false);
    assert_eq!(g.cell(1, 0), "1,5");
    assert_eq!(g.cell(1, 1), "2");
}

#[test]
fn a_byte_order_mark_is_not_part_of_the_first_cell() {
    let g = Grid::from_text("\u{feff}a,b\n", false);
    assert_eq!(g.cell(0, 0), "a");
}

#[test]
fn an_edit_changes_only_its_cell() {
    let mut g = Grid::from_text("\u{feff}a;\"b\";c\r\n-5;\"x\";+1\r\n@u;v;w", false);
    set_cell(&mut g, 1, 1, "y;z");
    assert_eq!(g.to_text(), "\u{feff}a;\"b\";c\r\n-5;\"y;z\";+1\r\n@u;v;w");
    // No formula guard: what was typed is what is saved.
    set_cell(&mut g, 2, 0, "=1+2");
    assert!(g.to_text().ends_with("\r\n=1+2;v;w"), "{:?}", g.to_text());
}

#[test]
fn new_rows_and_columns_use_the_files_dialect() {
    let mut g = Grid::from_text("a;b\r\n1;2\r\n", false);
    press(&mut g, KeyCode::Down);
    g.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT), 10);
    assert_eq!(g.to_text(), "a;b\r\n1;2\r\n;\r\n");
    g.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::ALT), 10);
    assert_eq!(g.to_text(), "a;;b\r\n1;;2\r\n;;\r\n");
}

#[test]
fn sorting_keeps_each_rows_text_and_the_missing_final_newline() {
    let mut g = Grid::from_text("k\n\"b\"\n-1", false);
    press(&mut g, KeyCode::Char('s'));
    assert_eq!(g.to_text(), "k\n-1\n\"b\"");
}

/// A delimited file of one dialect, and the cells it holds.
#[derive(Debug, Clone)]
struct File {
    tsv: bool,
    text: String,
    cells: Vec<Vec<String>>,
}

fn file() -> impl Strategy<Value = File> {
    let delimiter = prop_oneof![Just(','), Just(';'), Just('\t'), Just('|')];
    let newline = prop_oneof![Just("\n"), Just("\r\n")];
    (
        delimiter,
        newline,
        any::<bool>(),
        any::<bool>(),
        (2usize..4).prop_flat_map(|cols| {
            prop::collection::vec(
                prop::collection::vec(("[a-z0-9 =+@.-]{1,6}", any::<bool>()), cols),
                1..5,
            )
        }),
    )
        .prop_map(|(delimiter, newline, bom, last_newline, rows)| {
            let mut text = String::new();
            if bom {
                text.push('\u{feff}');
            }
            let count = rows.len();
            for (i, row) in rows.iter().enumerate() {
                let line: Vec<String> = row
                    .iter()
                    .map(|(value, quoted)| {
                        if *quoted {
                            format!("\"{value}\"")
                        } else {
                            value.clone()
                        }
                    })
                    .collect();
                text.push_str(&line.join(&delimiter.to_string()));
                if i + 1 < count || last_newline {
                    text.push_str(newline);
                }
            }
            File {
                tsv: false,
                text,
                cells: rows
                    .into_iter()
                    .map(|r| r.into_iter().map(|(v, _)| v).collect())
                    .collect(),
            }
        })
}

proptest! {
    /// Opening and saving a generated file of each dialect changes nothing,
    /// and the cells are the ones written.
    #[test]
    fn open_and_save_is_the_identity(f in file()) {
        let g = Grid::from_text(&f.text, f.tsv);
        prop_assert_eq!(g.to_text(), f.text);
        prop_assert_eq!(g.row_count(), f.cells.len());
        for (r, row) in f.cells.iter().enumerate() {
            for (c, value) in row.iter().enumerate() {
                prop_assert_eq!(g.cell(r, c), value.as_str());
            }
        }
    }

    /// Any text at all survives an open and a save.
    #[test]
    fn open_and_save_keeps_any_text(text in "[a,;|\"\t\r\n =-]{0,40}", tsv in any::<bool>()) {
        prop_assert_eq!(Grid::from_text(&text, tsv).to_text(), text);
    }
}
