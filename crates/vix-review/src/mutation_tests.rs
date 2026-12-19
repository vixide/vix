//! Edge cases a mutation pass (`cargo mutants`) found untested: wrapping at
//! exactly the width, the two-pane view's scrolling, hunk navigation across
//! files, line lookups by side, comments replaced and deleted beside their
//! anchors, placing old-side comments, the exports' code blocks, word marks
//! and the store name's hash.
//!
//! Four survivors are equivalent and left alone: in `SideBySide::view_start`
//! `selected < first` as `<=` returns the same row when the two are equal; in
//! `on_side` the `Side::New` guard as `true` changes nothing, since a removed
//! line has no new number; `BoundReview::pad` as a no-op, and `index <
//! anchors.len()` in `edit_comment` as `<=`, change nothing because every
//! method that could leave the anchors short pads them first.

use super::*;

/// A new file `f` holding `lines`.
fn added(lines: &[&str]) -> String {
    let mut d = format!(
        "diff --git a/f b/f\n--- /dev/null\n+++ b/f\n@@ -0,0 +1,{} @@\n",
        lines.len()
    );
    for l in lines {
        d.push('+');
        d.push_str(l);
        d.push('\n');
    }
    d
}

/// `f` with one hunk of `body` (marked lines) at old line `old`, new line `new`.
fn hunk(old: usize, new: usize, body: &str) -> String {
    format!("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -{old},9 +{new},9 @@\n{body}")
}

#[test]
fn text_exactly_as_wide_as_the_width_stays_on_one_line() {
    assert_eq!(wrap_text("abcd", 4).len(), 1);
    assert_eq!(wrap_text("abcde", 4).len(), 2);
    // A character wider than the width still starts the first line.
    assert_eq!(wrap_text("世", 1), vec![(0, 1)]);
}

#[test]
fn the_two_pane_view_scrolls_only_as_far_as_it_must() {
    let r = Review::new("a..b", &added(&["a", "b", "c", "d", "e", "f"]));
    let sbs = r.side_by_side();
    let pairs: Vec<usize> = (0..sbs.rows.len())
        .filter(|&i| matches!(sbs.rows[i].kind, PaneKind::Pair { .. }))
        .collect();
    let (top, cursor_row) = (pairs[0], pairs[3]);
    let top_inline = sbs.rows[top].first;
    let cursor = sbs.rows[cursor_row].first;
    let span = cursor_row - top + 1;
    // Exactly enough room: nothing scrolls.
    assert_eq!(sbs.view_start(top_inline, cursor, span, |_| 1), top);
    // Plenty of room: nothing scrolls either.
    assert_eq!(sbs.view_start(top_inline, cursor, span + 10, |_| 1), top);
    // Rows taller than the view: the cursor's row comes first, never past it.
    assert_eq!(sbs.view_start(top_inline, cursor, 3, |_| 100), cursor_row);
}

#[test]
fn hunk_navigation_stops_at_a_file_and_moves_forward() {
    let two = format!(
        "{}{}",
        hunk(1, 1, " a\n-b\n+c\n"),
        hunk(1, 1, " x\n-y\n+z\n")
            .replace("a/f b/f", "a/g b/g")
            .replace("--- a/f\n+++ b/f", "--- a/g\n+++ b/g")
    );
    let r = Review::new("a..b", &two).render();
    let second_file = r
        .targets
        .iter()
        .position(|t| matches!(t, Target::File(1)))
        .unwrap();
    assert_eq!(
        r.hunk_at(second_file),
        None,
        "a file heading belongs to no hunk"
    );
    let hunks = r.hunk_rows();
    assert_eq!(hunks.len(), 2);
    assert_eq!(r.next_hunk(hunks[0]), Some(hunks[1]));
}

#[test]
fn changed_lines_counts_added_and_removed_only() {
    assert_eq!(
        Review::new("a..b", &hunk(1, 1, " keep\n-old\n+new\n+more\n")).changed_lines(),
        3
    );
}

#[test]
fn lookups_match_file_side_and_line_together() {
    let mut r = Review::new("a..b", &hunk(1, 1, " keep\n-old\n+new\n"));
    r.set_comment("f", Side::New, 2, "new", "on new");
    r.set_comment("f", Side::Old, 2, "old", "on old");
    r.set_comment("g", Side::New, 2, "", "other file");
    assert_eq!(r.comment_text("f", Side::Old, 2), Some("on old"));
    assert_eq!(r.comment_text("g", Side::New, 2), Some("other file"));
    assert_eq!(r.comment_text("f", Side::New, 2), Some("on new"));
    assert_eq!(r.line_text(0, Side::New, 2), Some("new"));
    assert_eq!(r.line_text(0, Side::Old, 2), Some("old"));
    // A context line is on the new side only.
    assert_eq!(r.line_text(0, Side::Old, 1), None);
    // The plain export shows a comment's code.
    assert!(
        r.to_markdown().contains("```\n  new\n  ```"),
        "{}",
        r.to_markdown()
    );
}

#[test]
fn a_context_cell_keeps_its_old_number_on_the_left() {
    let sbs = Review::new("a..b", &hunk(5, 7, " ctx\n")).side_by_side();
    let pair = sbs.rows.iter().find_map(|r| match &r.kind {
        PaneKind::Pair {
            left: Some(l),
            right: Some(rt),
        } => Some((l.number, rt.number)),
        _ => None,
    });
    assert_eq!(pair, Some((5, 7)));
}

#[test]
fn a_file_with_no_hunks_is_not_a_patch() {
    let mode = "diff --git a/x b/x\nold mode 100644\nnew mode 100755\n";
    assert_eq!(Review::new("a..b", mode).patch_counts(), (0, 0));
}

#[test]
fn word_marks_keep_a_change_that_reaches_the_end() {
    let sbs = Review::new("a..b", &hunk(1, 1, "-abc def\n+abc xyz\n")).side_by_side();
    let right = sbs.rows.iter().find_map(|r| match &r.kind {
        PaneKind::Pair { right: Some(c), .. } if c.kind == LineKind::Added => Some(c.marks.clone()),
        _ => None,
    });
    assert!(
        right.is_some_and(|m| !m.is_empty()),
        "the changed word is marked"
    );
}

#[test]
fn the_store_name_hash_is_fnv1a() {
    assert!(
        store_name("a").ends_with("-af63dc4c8601ec8c"),
        "{}",
        store_name("a")
    );
}

#[test]
fn replacing_a_comment_keeps_its_neighbours() {
    let mut r = BoundReview::new(
        "a..b",
        &hunk(1, 1, " keep\n-old\n+new\n+more\n"),
        Some("r1"),
    );
    r.set_comment("f", Side::New, 2, "a");
    r.set_comment("f", Side::Old, 2, "b");
    r.set_comment("f", Side::New, 3, "c");
    r.set_comment("f", Side::New, 2, "a2");
    assert_eq!(r.comments.len(), 3);
    assert_eq!(r.comment_text("f", Side::New, 2), Some("a2"));
    assert_eq!(r.comment_text("f", Side::Old, 2), Some("b"));
    assert_eq!(r.comment_text("f", Side::New, 3), Some("c"));
}

#[test]
fn deleting_a_comment_drops_its_anchor_too() {
    let mut r = BoundReview::new("a..b", &added(&["a", "b"]), Some("r1"));
    r.set_comment("f", Side::New, 1, "first");
    r.replace_diff(&added(&["a", "b"]), Some("r2"));
    r.set_comment("f", Side::New, 2, "second");
    assert!(!r.edit_comment(0, ""));
    assert_eq!(r.comments.len(), 1);
    assert_eq!(r.anchor(0).and_then(|a| a.revision.as_deref()), Some("r2"));
}

#[test]
fn an_old_side_comment_is_placed_on_its_removed_line() {
    let mut r = BoundReview::new("a..b", &hunk(1, 1, "-x\n a\n"), Some("r1"));
    r.set_comment("f", Side::Old, 1, "about x");
    // Another revision: the removed x is still there, and a context line
    // now holds x too (on the old side as well).
    r.replace_diff(&hunk(1, 1, "-x\n x\n"), Some("r2"));
    assert_eq!(r.outdated_count(), 0);
    assert_eq!(r.comment_text("f", Side::Old, 1), Some("about x"));
}

#[test]
fn at_the_same_revision_a_comment_stays_on_its_line() {
    let mut r = BoundReview::new("a..b", &added(&["x", "x"]), Some("r1"));
    r.set_comment("f", Side::New, 2, "second x");
    let json = r.to_json();
    let mut again = BoundReview::new("a..b", &added(&["x", "x"]), Some("r1"));
    assert!(again.load_json(&json));
    assert_eq!((again.comments[0].line, again.outdated_count()), (2, 0));
    // Same revision, but the line no longer holds its code: it moves to the
    // one line that does.
    let mut moved = BoundReview::new("a..b", &added(&["x", "y"]), Some("r1"));
    assert!(moved.load_json(&json));
    assert_eq!((moved.comments[0].line, moved.outdated_count()), (1, 0));
}

#[test]
fn an_outdated_comment_without_an_excerpt_shows_its_code() {
    let mut old = Review::new("a..b", &added(&["a", "b"]));
    old.set_comment("f", Side::New, 2, "b", "legacy");
    old.set_comment("g", Side::New, 1, "q", "other");
    let mut r = BoundReview::new("a..b", &added(&["p"]), None);
    assert!(r.load_json(&old.to_json()));
    assert!(
        r.render().text.contains("       | b"),
        "{}",
        r.render().text
    );
    let md = r.to_markdown();
    assert!(md.contains("```\n  b\n  ```"), "{md}");
    assert_eq!(md.matches("## `f`").count(), 1);
    assert_eq!(md.matches("## `g`").count(), 1);
}
