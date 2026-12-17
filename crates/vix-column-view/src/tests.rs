use super::*;

fn key(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn code(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn shift(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::SHIFT)
}

fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}

fn alt_shift(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT | KeyModifiers::SHIFT)
}

fn ctrl_c() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)
}

const DOC: &str = "\
* Parent
:PROPERTIES:
:COLUMNS: %ITEM %TODO %25EFFORT(Effort){:mean} %Owner
:EFFORT: unused
:Owner_ALL: Tammy Mark
:END:
** Child
:PROPERTIES:
:EFFORT: 1h
:OWNER: Tammy
:END:
";

fn spec_text() -> String {
    DOC.to_string()
}

#[test]
fn opens_and_navigates() {
    let text = spec_text();
    let mut view = ColumnView::open(&text, 0, (2026, 8, 12), None);
    assert_eq!(view.row_count(), 2);
    assert_eq!(view.col_count(), 4);
    let mut buf = text;
    assert_eq!(
        view.handle_key(code(KeyCode::Down), &mut buf),
        Outcome::Consumed
    );
    assert_eq!(view.row(), 1);
    view.handle_key(code(KeyCode::Right), &mut buf);
    assert_eq!(view.col(), 1);
    view.handle_key(code(KeyCode::Up), &mut buf);
    assert_eq!(view.row(), 0, "clamped at top");
}

#[test]
fn edits_a_field_and_recomputes_ancestor_summary() {
    let text = spec_text();
    let mut view = ColumnView::open(&text, 0, (2026, 8, 12), None);
    let mut buf = text;
    view.handle_key(code(KeyCode::Down), &mut buf); // Child row
    view.handle_key(code(KeyCode::Right), &mut buf); // TODO
    view.handle_key(code(KeyCode::Right), &mut buf); // EFFORT
    view.handle_key(key('e'), &mut buf);
    assert!(view.is_editing());
    assert_eq!(view.edit_buffer(), "1h", "seeded with the raw value");
    view.handle_key(code(KeyCode::Backspace), &mut buf);
    view.handle_key(code(KeyCode::Backspace), &mut buf);
    for c in "3h".chars() {
        view.handle_key(key(c), &mut buf);
    }
    view.handle_key(code(KeyCode::Enter), &mut buf);
    assert!(!view.is_editing());
    assert!(buf.contains(":EFFORT:   3h"), "{buf:?}");
    assert_eq!(view.cell(1, 2), "3h", "child's own display updated");
    assert_eq!(
        view.cell(0, 2),
        "3h 0min",
        "parent's :mean summary recomputed instantly"
    );
}

#[test]
fn allowed_value_cycling_and_digit_select() {
    let text = spec_text();
    let mut view = ColumnView::open(&text, 0, (2026, 8, 12), None);
    let mut buf = text;
    view.handle_key(code(KeyCode::Down), &mut buf);
    view.col = 3; // OWNER column, already "Tammy" (index 0 of the ALL list)
    view.handle_key(shift(KeyCode::Right), &mut buf);
    assert_eq!(view.cell(1, 3), "Mark", "cycled forward from Tammy");
    view.handle_key(shift(KeyCode::Right), &mut buf);
    assert_eq!(view.cell(1, 3), "Tammy", "wraps");
    view.handle_key(key('2'), &mut buf);
    assert_eq!(view.cell(1, 3), "Mark", "digit-select is 1-indexed");
    view.handle_key(shift(KeyCode::Left), &mut buf);
    assert_eq!(view.cell(1, 3), "Tammy", "S-Left cycles backward");
}

#[test]
fn todo_column_falls_back_to_the_files_keywords() {
    let doc = "#+TODO: TODO NEXT | DONE\n* TODO Task\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let mut buf = doc.to_string();
    view.col = 1; // TODO column of the hardcoded default spec
    view.handle_key(shift(KeyCode::Right), &mut buf);
    assert!(
        view.cell(0, 1) == "NEXT",
        "cycled to the file's next keyword: {}",
        view.cell(0, 1)
    );
}

#[test]
fn checkbox_toggle_via_ctrl_c_ctrl_c() {
    let doc = "#+COLUMNS: %ITEM %Done\n* Top\n** Child\n:PROPERTIES:\n:Done: [ ]\n:END:\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let mut buf = doc.to_string();
    view.handle_key(code(KeyCode::Down), &mut buf);
    view.handle_key(code(KeyCode::Right), &mut buf);
    assert_eq!(view.cell(1, 1), "[ ]");
    view.handle_key(ctrl_c(), &mut buf);
    assert_eq!(view.handle_key(ctrl_c(), &mut buf), Outcome::Consumed);
    assert_eq!(view.cell(1, 1), "[X]");
    view.handle_key(ctrl_c(), &mut buf);
    assert_eq!(view.handle_key(ctrl_c(), &mut buf), Outcome::Consumed);
    assert_eq!(view.cell(1, 1), "[ ]");
}

#[test]
fn ctrl_c_ctrl_c_closes_off_a_non_checkbox_field() {
    let doc = "* Task\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let mut buf = doc.to_string();
    view.handle_key(ctrl_c(), &mut buf);
    assert_eq!(view.handle_key(ctrl_c(), &mut buf), Outcome::Close);
}

#[test]
fn column_narrow_widen_insert_delete_move() {
    let doc = "* Top\n** Child\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let buf_text = doc.to_string();
    let base = view.column_width(0);
    view.handle_key(key('<'), &mut buf_text.clone());
    assert_eq!(view.column_width(0), base - 1);
    view.handle_key(key('>'), &mut buf_text.clone());
    view.handle_key(key('>'), &mut buf_text.clone());
    assert_eq!(view.column_width(0), base + 1);

    let before = view.col_count();
    view.insert_column_before("NEW", &buf_text);
    assert_eq!(view.col_count(), before + 1);
    assert_eq!(view.columns()[0].property, "NEW");

    let mut buf = buf_text.clone();
    view.handle_key(alt_shift(KeyCode::Left), &mut buf);
    assert_eq!(view.col_count(), before, "S-M-Left deletes the column");

    let mut buf = buf_text.clone();
    view.handle_key(alt(KeyCode::Right), &mut buf);
    assert_eq!(view.col(), 1, "M-Right swaps toward the end");
}

#[test]
fn insert_column_prompt_outcome() {
    let doc = "* Top\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let mut buf = doc.to_string();
    assert_eq!(
        view.handle_key(alt_shift(KeyCode::Right), &mut buf),
        Outcome::NeedsColumnPrompt
    );
}

#[test]
fn move_row_follows_the_moved_headline() {
    // A leading blank line puts the view before the first headline, so it
    // resolves file-scope (both top-level siblings visible) rather than
    // scoping to a single headline's own (single-node) subtree.
    let doc = "\n* A\n* B\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let mut buf = doc.to_string();
    view.handle_key(code(KeyCode::Down), &mut buf); // select B
    assert_eq!(view.cell(view.row(), 0), "B");
    view.handle_key(alt(KeyCode::Up), &mut buf);
    assert!(
        buf.find("* B").unwrap() < buf.find("* A").unwrap(),
        "B moved above A: {buf:?}"
    );
    assert_eq!(view.cell(view.row(), 0), "B", "selection follows the move");
}

#[test]
fn allowed_value_list_edit_writes_property_all_and_updates_session() {
    let doc = "* Top\n** Child\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    view.insert_column_before("Status", doc);
    let mut buf = doc.to_string();
    view.handle_key(key('a'), &mut buf);
    assert!(view.is_editing_allowed());
    for c in "Todo Doing Done".chars() {
        view.handle_key(key(c), &mut buf);
    }
    view.handle_key(code(KeyCode::Enter), &mut buf);
    assert!(!view.is_editing_allowed());
    assert!(buf.contains(":Status_ALL: Todo Doing Done"), "{buf:?}");
    view.handle_key(shift(KeyCode::Right), &mut buf);
    assert_eq!(view.cell(view.row(), view.col()), "Todo");
}

#[test]
fn quit_closes() {
    let doc = "* Task\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let mut buf = doc.to_string();
    assert_eq!(view.handle_key(key('q'), &mut buf), Outcome::Close);
    assert_eq!(
        view.handle_key(code(KeyCode::Esc), &mut buf),
        Outcome::Close
    );
}

fn open_doc(doc: &str) -> (ColumnView, String) {
    (
        ColumnView::open(doc, 0, (2026, 8, 12), None),
        doc.to_string(),
    )
}

#[test]
fn escape_abandons_a_free_text_edit_without_touching_the_buffer() {
    let (mut view, mut buf) = open_doc(DOC);
    let original = buf.clone();
    view.handle_key(code(KeyCode::Down), &mut buf);
    view.col = 2;
    view.handle_key(key('e'), &mut buf);
    view.handle_key(key('x'), &mut buf);
    view.handle_key(code(KeyCode::Tab), &mut buf);
    assert_eq!(view.edit_buffer(), "1hx", "other keys are ignored");
    assert_eq!(
        view.handle_key(code(KeyCode::Esc), &mut buf),
        Outcome::Consumed,
        "Esc in edit mode does not close the view"
    );
    assert!(!view.is_editing());
    assert_eq!(view.edit_buffer(), "");
    assert_eq!(buf, original);
}

#[test]
fn allowed_list_editor_backspaces_cancels_and_quotes_spaces() {
    let (mut view, mut buf) = open_doc(DOC);
    view.col = 3; // Owner, with `Tammy Mark` declared
    view.handle_key(key('a'), &mut buf);
    assert_eq!(view.edit_buffer(), "Tammy Mark", "seeded with the list");
    view.handle_key(code(KeyCode::Backspace), &mut buf);
    view.handle_key(code(KeyCode::Down), &mut buf);
    assert_eq!(view.edit_buffer(), "Tammy Mar");
    view.handle_key(code(KeyCode::Esc), &mut buf);
    assert!(!view.is_editing_allowed());
    assert_eq!(buf, DOC, "cancel leaves the text alone");
    // Re-edit: a quoted entry containing a space survives the round trip.
    view.handle_key(key('a'), &mut buf);
    for _ in 0.."Tammy Mark".len() {
        view.handle_key(code(KeyCode::Backspace), &mut buf);
    }
    for c in "\"Big Tammy\" Mark".chars() {
        view.handle_key(key(c), &mut buf);
    }
    view.handle_key(code(KeyCode::Enter), &mut buf);
    assert!(buf.contains(":Owner_ALL: \"Big Tammy\" Mark"), "{buf}");
    view.handle_key(key('1'), &mut buf);
    assert_eq!(
        view.cell(0, 3),
        "Big Tammy",
        "entry one applied to the selected row"
    );
}

#[test]
fn allowed_list_for_a_file_without_headings_creates_a_file_level_drawer() {
    let doc = "#+COLUMNS: %ITEM %Status\n* Top\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let mut buf = doc.to_string();
    view.col = 1;
    view.handle_key(key('a'), &mut buf);
    for c in "A B".chars() {
        view.handle_key(key(c), &mut buf);
    }
    view.handle_key(code(KeyCode::Enter), &mut buf);
    assert!(buf.contains(":Status_ALL: A B"), "{buf}");
    assert!(buf.contains(":PROPERTIES:"), "{buf}");
}

#[test]
fn file_level_property_updates_in_place_or_extends_an_existing_drawer() {
    let with_drawer = ":PROPERTIES:\n:Owner_ALL: old\n:END:\n#+COLUMNS: %ITEM\n* Top\n";
    let out = write_file_level_property(with_drawer, "Owner_ALL", "new vals");
    assert_eq!(
        out,
        ":PROPERTIES:\n:Owner_ALL: new vals\n:END:\n#+COLUMNS: %ITEM\n* Top\n"
    );
    let other = ":PROPERTIES:\n:OTHER: x\n:END:\n* Top\n";
    let out = write_file_level_property(other, "Owner_ALL", "a b");
    assert_eq!(
        out,
        ":PROPERTIES:\n:OTHER: x\n:Owner_ALL: a b\n:END:\n* Top\n"
    );
    let unterminated = ":PROPERTIES:\n:OTHER: x\n* Top\n";
    let out = write_file_level_property(unterminated, "K", "v");
    assert_eq!(
        out, ":PROPERTIES:\n:OTHER: x\n:PROPERTIES:\n:K: v\n:END:\n* Top\n",
        "an unterminated drawer is skipped; a fresh one goes before the first heading"
    );
    let none = "intro";
    assert_eq!(
        write_file_level_property(none, "K", "v"),
        "intro\n:PROPERTIES:\n:K: v\n:END:"
    );
}

#[test]
fn quoting_round_trips_and_tokenizes_loosely() {
    assert_eq!(
        tokenize_quoted("  a \"b c\"  \"\" d\"x"),
        vec!["a", "b c", "", "d\"x"]
    );
    assert_eq!(
        tokenize_quoted("\"unterminated tail"),
        vec!["unterminated tail"]
    );
    assert_eq!(tokenize_quoted("   "), Vec::<String>::new());
    let vals: Vec<String> = ["plain", "two words", ""].map(String::from).to_vec();
    assert_eq!(join_quoted(&vals), "plain \"two words\" \"\"");
    assert_eq!(tokenize_quoted(&join_quoted(&vals)), vals);
}

#[test]
fn show_value_reports_the_raw_cell_once() {
    let (mut view, mut buf) = open_doc(DOC);
    view.handle_key(code(KeyCode::Down), &mut buf);
    view.col = 2;
    assert_eq!(view.take_status(), None);
    view.handle_key(key('v'), &mut buf);
    assert_eq!(view.take_status().as_deref(), Some("1h"));
    assert_eq!(view.take_status(), None, "taken once");
}

#[test]
fn cursor_clamps_at_every_edge() {
    let (mut view, mut buf) = open_doc(DOC);
    view.handle_key(code(KeyCode::Left), &mut buf);
    assert_eq!(view.col(), 0);
    for _ in 0..10 {
        view.handle_key(code(KeyCode::Right), &mut buf);
        view.handle_key(code(KeyCode::Down), &mut buf);
    }
    assert_eq!((view.row(), view.col()), (1, 3));
    view.handle_key(key('z'), &mut buf);
    assert_eq!((view.row(), view.col()), (1, 3), "unbound key is inert");
}

#[test]
fn column_width_follows_declared_title_content_and_bounds() {
    let (mut view, _) = open_doc(DOC);
    assert_eq!(view.column_width(2), 25, "declared width wins");
    assert_eq!(view.column_width(99), 3, "unknown column");
    // Header "Owner" (5) vs content "Tammy" (5).
    assert_eq!(view.column_width(3), 5);
    assert_eq!(view.column_width(1), 4, "TODO header");
    for _ in 0..30 {
        view.col = 2;
        view.narrow();
    }
    assert_eq!(view.column_width(2), 3, "never narrower than three");
    view.col = 99;
    view.widen();
    view.narrow();
    assert_eq!(view.column_width(2), 3, "out-of-range column is ignored");
    let long = format!("* {}\n", "x".repeat(80));
    let long_view = ColumnView::open(&long, 0, (2026, 8, 12), None);
    assert_eq!(long_view.column_width(0), 40, "auto width tops out at 40");
}

#[test]
fn scrolling_keeps_the_selected_row_inside_the_window() {
    let mut doc = String::from("\n");
    for i in 0..20 {
        std::fmt::Write::write_fmt(&mut doc, format_args!("* H{i}\n")).unwrap();
    }
    let mut view = ColumnView::open(&doc, 0, (2026, 8, 12), None);
    let mut buf = doc.clone();
    assert_eq!(view.row_count(), 20);
    view.ensure_row_visible(0);
    assert_eq!(view.row_scroll(), 0, "height clamps to at least one");
    for _ in 0..12 {
        view.handle_key(code(KeyCode::Down), &mut buf);
    }
    view.ensure_row_visible(5);
    assert_eq!(view.row(), 12);
    assert_eq!(view.row_scroll(), 8, "row is the last visible one");
    for _ in 0..10 {
        view.handle_key(code(KeyCode::Up), &mut buf);
    }
    view.ensure_row_visible(5);
    assert_eq!(view.row_scroll(), 2);
    view.ensure_row_visible(100);
    assert_eq!(view.row_scroll(), 0, "everything fits");
    let (mut empty, _) = open_doc("");
    empty.ensure_row_visible(5);
    assert_eq!(empty.row_scroll(), 0);
}

#[test]
fn column_moves_stop_at_the_ends_and_the_last_column_cannot_be_deleted() {
    let (mut view, mut buf) = open_doc("* Top\n");
    let n = view.col_count();
    view.handle_key(alt(KeyCode::Left), &mut buf);
    assert_eq!(view.col(), 0, "cannot move left of the first column");
    view.col = n - 1;
    let last = view.columns()[n - 1].property.clone();
    view.handle_key(alt(KeyCode::Right), &mut buf);
    assert_eq!(view.col(), n - 1);
    assert_eq!(view.columns()[n - 1].property, last, "order unchanged");
    // Swap moves the property along with the cursor.
    view.col = 1;
    let (a, b) = (
        view.columns()[0].property.clone(),
        view.columns()[1].property.clone(),
    );
    view.handle_key(alt(KeyCode::Left), &mut buf);
    assert_eq!(view.col(), 0);
    assert_eq!(
        (
            view.columns()[0].property.clone(),
            view.columns()[1].property.clone()
        ),
        (b, a)
    );
    // Delete columns until one remains; the last cannot go.
    for _ in 0..(n + 2) {
        view.handle_key(alt_shift(KeyCode::Left), &mut buf);
    }
    assert_eq!(view.col_count(), 1);
}

#[test]
fn inserting_a_blank_column_name_is_ignored_and_names_are_trimmed() {
    let (mut view, buf) = open_doc("* Top\n");
    let n = view.col_count();
    view.insert_column_before("   ", &buf);
    assert_eq!(view.col_count(), n);
    view.insert_column_before("  Cost ", &buf);
    assert_eq!(view.col_count(), n + 1);
    assert_eq!(view.columns()[view.col()].property, "Cost");
}

#[test]
fn cycling_handles_unlisted_values_digits_beyond_the_list_and_wraps_back() {
    let (mut view, mut buf) = open_doc(DOC);
    view.handle_key(code(KeyCode::Down), &mut buf);
    view.col = 3;
    view.handle_key(key('9'), &mut buf);
    assert_eq!(view.cell(1, 3), "Tammy", "digit past the list does nothing");
    view.handle_key(key('0'), &mut buf);
    assert_eq!(view.cell(1, 3), "Tammy", "0 means entry ten");
    view.handle_key(key('p'), &mut buf);
    assert_eq!(
        view.cell(1, 3),
        "Mark",
        "backward from the first wraps to the last"
    );
    view.handle_key(shift(KeyCode::Right), &mut buf);
    assert_eq!(view.cell(1, 3), "Tammy", "S-Right goes forward");
    // A column with no allowed list never changes.
    view.col = 2;
    let before = buf.clone();
    view.handle_key(key('n'), &mut buf);
    view.handle_key(key('1'), &mut buf);
    assert_eq!(buf, before);
    // A value outside the list starts the cycle at the first entry.
    view.col = 3;
    view.handle_key(key('e'), &mut buf);
    for _ in 0..5 {
        view.handle_key(code(KeyCode::Backspace), &mut buf);
    }
    for c in "Zed".chars() {
        view.handle_key(key(c), &mut buf);
    }
    view.handle_key(code(KeyCode::Enter), &mut buf);
    assert_eq!(view.cell(1, 3), "Zed");
    view.handle_key(key('p'), &mut buf);
    assert_eq!(view.cell(1, 3), "Tammy");
}

#[test]
fn an_empty_checkbox_summary_cell_toggles_on() {
    let doc = "#+COLUMNS: %ITEM %Done{X/}\n* Top\n** Child\n";
    let mut view = ColumnView::open(doc, 0, (2026, 8, 12), None);
    let mut buf = doc.to_string();
    view.handle_key(code(KeyCode::Down), &mut buf);
    view.handle_key(code(KeyCode::Right), &mut buf);
    view.handle_key(ctrl_c(), &mut buf);
    view.handle_key(ctrl_c(), &mut buf);
    assert!(buf.contains(":Done:     [X]"), "{buf}");
    assert_eq!(view.cell(1, 1), "[X]");
}

#[test]
fn a_non_chord_key_disarms_the_pending_ctrl_c() {
    let doc = "* Task\n";
    let (mut view, mut buf) = open_doc(doc);
    view.handle_key(ctrl_c(), &mut buf);
    view.handle_key(key('z'), &mut buf);
    assert_eq!(
        view.handle_key(ctrl_c(), &mut buf),
        Outcome::Consumed,
        "the chord restarted, so this is a first C-c again"
    );
}

#[test]
fn rows_move_down_and_rebuild_keys_resync() {
    let doc = "\n* A\n* B\n";
    let (mut view, mut buf) = open_doc(doc);
    view.handle_key(alt(KeyCode::Down), &mut buf);
    assert!(
        buf.find("* B").unwrap() < buf.find("* A").unwrap(),
        "{buf:?}"
    );
    assert_eq!(view.cell(view.row(), 0), "A", "selection follows A down");
    // Moving the last row further down is a no-op.
    let before = buf.clone();
    view.handle_key(alt(KeyCode::Down), &mut buf);
    assert_eq!(buf, before);
    // External edits are picked up by `r` (`g` is the shared first row).
    buf = buf.replace("* B", "* Renamed");
    view.handle_key(key('r'), &mut buf);
    assert!((0..view.row_count()).any(|r| view.cell(r, 0) == "Renamed"));
    view.handle_key(key('g'), &mut buf);
    assert_eq!(view.row(), 0);
}

#[test]
fn cell_lookup_outside_the_table_is_empty() {
    let (view, _) = open_doc(DOC);
    assert_eq!(view.cell(99, 0), "");
    assert_eq!(view.cell(0, 99), "");
    assert!(!view.is_editing() && !view.is_editing_allowed());
    assert_eq!(view.columns().len(), 4);
}

#[test]
fn l4_defensive_out_of_range_and_stale_buffer_paths() {
    let (mut view, mut buf) = open_doc(DOC);
    // Out-of-range column in `allowed_values_for_current` and `commit_allowed_edit`.
    view.col = 99;
    assert_eq!(view.allowed_values_for_current(&buf), Vec::<String>::new());
    view.edit_buf = "a b".to_string();
    view.commit_allowed_edit(&mut buf);
    assert_eq!(view.edit_buf, "");

    // Out-of-range row in `commit_value` and `move_row`.
    view.col = 0;
    view.row = 99;
    let before = buf.clone();
    view.commit_value(&mut buf, "X");
    view.move_row(&mut buf, true);
    assert_eq!(buf, before);

    // Valid row index, but buffer was emptied externally so `apply_column_edit` returns None.
    view.row = 0;
    let mut empty = String::new();
    view.commit_value(&mut empty, "X");
    assert_eq!(empty, "");
}

#[test]
fn every_shared_key_works_in_column_view() {
    use vix_data_grid::{GridCommand, KEYS};
    let doc = "#+COLUMNS: %ITEM %Effort\n* Bravo\n:PROPERTIES:\n:Effort: 3\n:END:\n* alpha\n:PROPERTIES:\n:Effort: 1\n:END:\n* Charlie\n:PROPERTIES:\n:Effort: 2\n:END:\n";
    for row in KEYS {
        for binding in row.keys {
            let (mut view, mut buf) = open_doc(doc);
            view.set_checkboxes(true);
            view.handle_key(code(KeyCode::Down), &mut buf);
            let before = (view.row(), view.col());
            let token = binding.token();
            assert_eq!(
                view.handle_key(binding.event(), &mut buf),
                Outcome::Consumed,
                "{token}"
            );
            let at = (view.row(), view.col());
            match row.command {
                GridCommand::Up | GridCommand::PageUp | GridCommand::FirstRow => {
                    assert_eq!(at, (0, 0), "{token}");
                }
                GridCommand::Down | GridCommand::PageDown | GridCommand::LastRow => {
                    assert_eq!(at, (2, 0), "{token}");
                }
                GridCommand::Left | GridCommand::FirstColumn => assert_eq!(at, (1, 0), "{token}"),
                GridCommand::Right | GridCommand::LastColumn => assert_eq!(at, (1, 1), "{token}"),
                GridCommand::Sort => {
                    assert_eq!(
                        view.cell(0, 0),
                        "alpha",
                        "{token}: text without regard to case"
                    );
                    assert_eq!(view.cell(view.row(), 0), "alpha", "the cursor's row moved");
                }
                GridCommand::Filter => assert!(view.is_filtering(), "{token}"),
                GridCommand::FindNext | GridCommand::FindPrevious => {
                    assert_eq!(at, before, "{token}");
                    assert!(view.take_status().is_some(), "{token}: no query is said");
                }
                // "Charlie" is seven wide.
                GridCommand::Widen => assert_eq!(view.column_width(0), 8, "{token}"),
                GridCommand::Narrow => assert_eq!(view.column_width(0), 6, "{token}"),
                GridCommand::CopyCell => {
                    assert_eq!(view.take_copy().as_deref(), Some("alpha"), "{token}");
                }
                GridCommand::CopyRows => {
                    assert_eq!(view.take_copy().as_deref(), Some("alpha\t1"), "{token}");
                }
                GridCommand::ToggleRow => assert_eq!(view.selection_count().selected, 1, "{token}"),
                GridCommand::ToggleAll => assert_eq!(view.selection_count().selected, 3, "{token}"),
                GridCommand::ExtendUp | GridCommand::ExtendPageUp => {
                    assert_eq!(at, (0, 0), "{token}");
                    assert_eq!(view.selection_count().selected, 2, "{token}");
                }
                GridCommand::ExtendDown | GridCommand::ExtendPageDown => {
                    assert_eq!(at, (2, 0), "{token}");
                    assert_eq!(view.selection_count().selected, 2, "{token}");
                }
                GridCommand::AddSort => assert_eq!(view.cell(0, 0), "alpha", "{token}"),
                // Before a frame there is no drawn width to fit from.
                GridCommand::FitColumn => assert_eq!(view.column_width(0), 7, "{token}"),
                GridCommand::ContextMenu => assert_eq!(at, before, "{token}: the host's"),
                other => panic!("{other:?} is not tested"),
            }
            assert_eq!(buf, doc, "{token}: the outline is never changed");
        }
    }
}

#[test]
fn selection_is_off_by_default_and_says_so() {
    let (mut view, mut buf) = open_doc(DOC);
    assert!(!view.checkboxes());
    view.handle_key(key(' '), &mut buf);
    assert_eq!(view.selection_count().selected, 0);
    assert!(view.take_status().is_some(), "a refused key says so");
    view.handle_key(
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
        &mut buf,
    );
    assert!(view.take_status().is_some());
}

#[test]
fn the_selection_survives_a_sort_a_filter_and_an_edit() {
    let doc = "#+COLUMNS: %ITEM %Effort\n* Bravo\n:PROPERTIES:\n:Effort: 3\n:END:\n* alpha\n:PROPERTIES:\n:Effort: 1\n:END:\n";
    let (mut view, mut buf) = open_doc(doc);
    view.set_checkboxes(true);
    view.handle_key(key(' '), &mut buf); // Bravo
    view.handle_key(key('s'), &mut buf); // alpha, Bravo
    assert_eq!(view.cell(1, 0), "Bravo");
    assert_eq!(view.selection_count().selected, 1);
    view.handle_key(key('/'), &mut buf);
    view.handle_key(key('l'), &mut buf);
    view.handle_key(code(KeyCode::Enter), &mut buf);
    assert_eq!(view.row_count(), 1, "alpha only");
    let count = view.selection_count();
    assert_eq!((count.selected, count.visible, count.hidden), (0, 1, 1));
    view.handle_key(key('n'), &mut buf);
    assert_eq!(view.cell(view.row(), view.col()), "alpha");
    view.handle_key(key('/'), &mut buf);
    view.handle_key(code(KeyCode::Esc), &mut buf);
    assert_eq!(view.row_count(), 2);
    view.toggle_row(0);
    view.handle_key(key('Y'), &mut buf);
    assert_eq!(view.take_copy().as_deref(), Some("alpha\t1\nBravo\t3"));
    view.toggle_all_rows();
    assert_eq!(
        view.selection_count().selected,
        0,
        "all were selected: cleared"
    );
}

/// T1034: a width set by hand is the column's `width_overrides` adjustment,
/// with no maximum; the menu's actions act on the selected headlines.
#[test]
fn hand_widths_are_the_width_overrides_and_rows_are_never_deleted() {
    use vix_data_grid::{Buffer, GridAction, GridControl, Look, Rect, refusal};
    let doc = "#+COLUMNS: %ITEM %N
* Alpha
:PROPERTIES:
:N: 1
:END:
* Beta
";
    let (mut view, _buf) = open_doc(doc);
    let area = Rect::new(0, 0, 80, 6);
    let mut b = Buffer::empty(area);
    view.draw(&Look::default(), area, &mut b);
    view.set_column_width(0, 60);
    view.draw(&Look::default(), area, &mut b);
    assert_eq!(view.view().widths()[0], 60, "past the 40 of the band");
    view.set_column_width(0, 1);
    view.draw(&Look::default(), area, &mut b);
    assert_eq!(view.view().widths()[0], 3, "at least 3");
    view.fit_column(0);
    view.draw(&Look::default(), area, &mut b);
    assert_eq!(
        view.view().widths()[0],
        5,
        "ITEM and Alpha are 4 and 5 wide"
    );
    assert_eq!(view.action_rows().len(), 1, "the cursor's row");
    assert_eq!(
        refusal(&view, GridAction::DeleteRows),
        Some("ui.grid_reason_outline_rows")
    );
    assert_eq!(
        refusal(&view, GridAction::SelectAll),
        Some("ui.grid_reason_no_checkboxes")
    );
}
