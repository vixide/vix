//! Unit tests of the review model: parsing, comments, rendering, the side-by-side view and bound reviews.

use super::*;

const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,3 @@ fn x\n keep\n-old\n+new\n tail\n@@ -10,1 +10,2 @@\n ctx\n+more\ndiff --git a/img.png b/img.png\nBinary files a/img.png and b/img.png differ\n";

#[test]
fn parses_files_hunks_and_line_numbers() {
    let files = parse(DIFF);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].path, "src/a.rs");
    assert_eq!(files[0].hunks.len(), 2);
    let l = &files[0].hunks[0].lines;
    assert_eq!(
        (l[1].kind, l[1].old, l[1].new),
        (LineKind::Removed, Some(2), None)
    );
    assert_eq!(
        (l[2].kind, l[2].old, l[2].new),
        (LineKind::Added, None, Some(2))
    );
    assert_eq!(files[0].hunks[1].lines[1].new, Some(11));
    assert!(files[1].binary && files[1].hunks.is_empty());
}

#[test]
fn render_maps_rows_and_navigates_hunks() {
    let r = Review::new("a..b", DIFF);
    let out = r.render();
    assert_eq!(out.text.lines().count(), out.targets.len());
    let hunks = out.hunk_rows();
    assert_eq!(hunks.len(), 2);
    assert_eq!(out.next_hunk(0), Some(hunks[0]));
    assert_eq!(out.next_hunk(hunks[1]), Some(hunks[0]));
    assert_eq!(out.prev_hunk(hunks[0]), Some(hunks[1]));
    assert_eq!(out.prev_hunk(hunks[1]), Some(hunks[0]));
}

#[test]
fn comments_render_under_their_line_and_can_be_removed() {
    let mut r = Review::new("a..b", DIFF);
    assert!(r.set_comment("src/a.rs", Side::New, 2, "new", "why?"));
    let out = r.render();
    let row = out.text.lines().position(|l| l == "+new").unwrap();
    assert_eq!(out.text.lines().nth(row + 1), Some("    >> why?"));
    assert!(matches!(out.targets[row + 1], Target::Comment(0)));
    assert_eq!(r.comment_text("src/a.rs", Side::New, 2), Some("why?"));
    // Replace, then clear with blank text.
    assert!(r.set_comment("src/a.rs", Side::New, 2, "new", "better"));
    assert_eq!(r.comments.len(), 1);
    assert!(!r.set_comment("src/a.rs", Side::New, 2, "new", "  "));
    assert_eq!(r.comments.len(), 0);
}

#[test]
fn line_text_finds_each_side() {
    let r = Review::new("a..b", DIFF);
    assert_eq!(r.line_text(0, Side::Old, 2), Some("old"));
    assert_eq!(r.line_text(0, Side::New, 2), Some("new"));
    assert_eq!(r.line_text(0, Side::New, 99), None);
}

#[test]
fn markdown_and_json_round_trip() {
    let mut r = Review::new("main..feat", DIFF);
    r.set_comment("src/a.rs", Side::Old, 2, "old", "restore this");
    r.set_comment("src/a.rs", Side::New, 2, "new", "rename");
    let md = r.to_markdown();
    assert!(md.starts_with("# Review of `main..feat`"));
    assert!(md.contains("## `src/a.rs`"));
    assert!(md.contains("- **Line 2 (old)**: restore this"));
    assert!(md.contains("- **Line 2**: rename"));
    let mut back = Review::new("main..feat", DIFF);
    assert!(back.load_json(&r.to_json()));
    assert_eq!(back.comments, r.comments);
    assert!(!back.load_json("not json"));
    assert_eq!(
        Review::new("x", "").to_markdown(),
        "# Review of `x`\n\nNo comments.\n"
    );
}

/// A diff of `f` whose new side is `lines` (all added, one hunk).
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

#[test]
fn bound_comments_record_revision_and_excerpt_and_round_trip() {
    let mut r = BoundReview::new("main..feat", &added(&["a", "b", "c", "d"]), Some("r1"));
    assert!(r.set_comment("f", Side::New, 4, "why d?"));
    assert_eq!(r.comments[0].code, "d");
    let a = r.anchor(0).unwrap();
    assert_eq!(a.revision.as_deref(), Some("r1"));
    assert_eq!(a.excerpt, vec!["+b", "+c", "+d"]);
    assert!(!a.outdated);
    let json = r.to_json();
    assert!(json.contains("\"revision\": \"r1\"") && json.contains("\"+c\""));
    let mut back = BoundReview::new("main..feat", &added(&["a", "b", "c", "d"]), Some("r1"));
    assert!(back.load_json(&json));
    assert_eq!(back.comments, r.comments);
    assert_eq!(back.anchor(0), r.anchor(0));
    // Another range's file never loads; the plain Review still reads it.
    let mut other = BoundReview::new("main..feat2", "", None);
    assert!(!other.load_json(&json));
    let mut plain = Review::new("main..feat", "");
    assert!(plain.load_json(&json) && plain.comments.len() == 1);
    // An older plain file loads, with empty anchors.
    let mut old = Review::new("main..feat", &added(&["a", "b", "c", "d"]));
    old.set_comment("f", Side::New, 2, "b", "legacy");
    let mut b = BoundReview::new("main..feat", &added(&["a", "b", "c", "d"]), None);
    assert!(b.load_json(&old.to_json()));
    assert_eq!(b.comment_text("f", Side::New, 2), Some("legacy"));
    assert_eq!(b.anchor(0), Some(&Anchor::default()));
}

#[test]
fn advancing_the_branch_moves_a_comment_with_its_line() {
    let mut r = BoundReview::new("main..feat", &added(&["a", "b", "c", "d"]), Some("r1"));
    r.set_comment("f", Side::New, 3, "about c");
    let saved = r.to_json();
    // Two lines were inserted above: the comment follows `c` to line 5.
    let mut next = BoundReview::new(
        "main..feat",
        &added(&["x", "y", "a", "b", "c", "d"]),
        Some("r2"),
    );
    assert!(next.load_json(&saved));
    assert_eq!(next.comments[0].line, 5);
    assert_eq!(next.outdated_count(), 0);
    assert_eq!(next.anchor(0).unwrap().revision.as_deref(), Some("r1"));
    assert!(next.render().text.contains("+c\n    >> about c\n"));
}

#[test]
fn a_changed_or_ambiguous_line_makes_the_comment_outdated_but_kept() {
    let mut r = BoundReview::new("main..feat", &added(&["a", "}", "b", "}"]), Some("r1"));
    r.set_comment("f", Side::New, 3, "about b");
    r.set_comment("f", Side::New, 4, "closing");
    // The second `}` now has the same context as another: ambiguous.
    // `b` is still unique (as far as its hunk reaches) and moves to 2.
    r.replace_diff(&added(&["}", "b", "}", "}", "b", "}"]), Some("r2"));
    assert_eq!(r.outdated_count(), 1, "{:?}", r.comments);
    assert_eq!(r.comments[0].line, 2);
    assert!(r.anchor(1).unwrap().outdated);
    // Then `b` changes too.
    r.replace_diff(&added(&["a", "}", "B", "}", "B", "}"]), Some("r3"));
    assert_eq!(r.outdated_count(), 2);
    let out = r.render();
    let lines: Vec<&str> = out.text.lines().collect();
    // Listed under the title with their excerpts, not at any line.
    assert_eq!(lines[1], "    >> (outdated) f:2: about b");
    assert_eq!(&lines[2..5], &["       | +a", "       | +}", "       | +b"]);
    assert!(matches!(out.targets[1], Target::Comment(0)));
    assert!(matches!(out.targets[2], Target::Comment(0)));
    assert_eq!(out.text.matches(">> ").count(), 2);
    assert!(out.text.contains("(outdated) f:4: closing"));
    // The two-pane layout counts the same rows.
    let sbs = r.side_by_side();
    for row in &sbs.rows {
        assert!(row.last < out.targets.len());
        if row.kind == PaneKind::Comment {
            assert_eq!(out.text.lines().nth(row.first), Some(row.text.as_str()));
        }
    }
    // Exported with their state, revision and context.
    let md = r.to_markdown();
    assert!(md.contains("Revision: `r3`"));
    assert!(md.contains("- **Line 2, outdated, written on `r1`**: about b"));
    assert!(md.contains("  ```diff\n  +a\n  +}\n  +b\n  ```"));
    assert!(r.to_json().contains("\"outdated\": true"));
    // A new comment on the same line number leaves the outdated one alone.
    assert_eq!(r.comment_text("f", Side::New, 3), None);
    r.set_comment("f", Side::New, 3, "new note");
    assert_eq!(r.comments.len(), 3);
    // Outdated comments are edited and removed by index.
    assert!(r.edit_comment(0, "still about b"));
    assert_eq!(r.comments[0].text, "still about b");
    assert!(!r.edit_comment(0, "  "));
    assert_eq!(r.comments.len(), 2);
    assert!(!r.edit_comment(99, "x"));
    // Back on the first revision `closing` is current again, and the
    // note written on `B` is the outdated one.
    r.replace_diff(&added(&["a", "}", "b", "}"]), Some("r1"));
    assert_eq!(r.outdated_count(), 1);
    assert!(!r.anchor(0).unwrap().outdated && r.anchor(1).unwrap().outdated);
    assert_eq!(r.revision(), Some("r1"));
    assert_eq!(r.review().range, "main..feat");
}

#[test]
fn a_comment_whose_file_left_the_diff_is_orphaned() {
    let mut r = BoundReview::new("a..b", DIFF, None);
    r.set_comment("src/a.rs", Side::Old, 2, "gone?");
    r.replace_diff(&added(&["x"]), None);
    assert_eq!(r.outdated_count(), 1);
    assert!(r.anchor(0).unwrap().orphaned);
    let md = r.to_markdown();
    assert!(md.contains("- **Line 2 (old), orphaned**: gone?"), "{md}");
    // Empty review, no revision: the plain layout.
    assert!(
        BoundReview::new("a..b", "", None)
            .to_markdown()
            .contains("No comments.")
    );
}

#[test]
fn store_name_is_a_safe_file_name() {
    assert_eq!(legacy_store_name("main..feature/x"), "main..feature_x");
    assert_eq!(legacy_store_name("stash@{0}"), "stash__0_");
    assert_eq!(legacy_store_name("../.."), "_..");
    assert_eq!(legacy_store_name(""), "review");
    let n = store_name("main..feature/x");
    assert!(n.starts_with("main..feature_x-") && n.len() == "main..feature_x-".len() + 16);
}

#[test]
fn ranges_that_sanitize_alike_get_distinct_files_and_comments() {
    assert_ne!(
        store_name("main..feature/api"),
        store_name("main..feature_api")
    );
    let mut a = Review::new("main..feature/api", DIFF);
    assert!(a.set_comment("src/a.rs", Side::New, 2, "new", "for api"));
    let saved = a.to_json();
    let mut b = Review::new("main..feature_api", DIFF);
    assert!(!b.load_json(&saved));
    assert_eq!(b.comments.len(), 0);
    let mut again = Review::new("main..feature/api", DIFF);
    assert!(again.load_json(&saved) && again.comments.len() == 1);
    // A legacy file with no range still loads.
    assert!(b.load_json(r#"{"comments":[]}"#));
}

#[test]
fn hunk_at_finds_the_enclosing_hunk() {
    let r = Review::new("a..b", DIFF).render();
    let rows = r.hunk_rows();
    assert_eq!(r.hunk_at(rows[0]), Some((0, 0)));
    assert_eq!(r.hunk_at(rows[0] + 2), Some((0, 0)));
    assert_eq!(r.hunk_at(rows[1] + 1), Some((0, 1)));
    assert_eq!(r.hunk_at(0), None);
    assert_eq!(r.hunk_at(rows[0] - 1), None, "the file heading is no hunk");
}

#[test]
fn hunk_patch_rebuilds_a_one_hunk_patch() {
    let review = Review::new("a..b", DIFF);
    assert_eq!(
        review.hunk_patch(0, 1).unwrap(),
        "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -10,1 +10,2 @@\n ctx\n+more\n"
    );
    assert!(review.hunk_patch(1, 0).is_none(), "binary file");
    assert!(review.hunk_patch(0, 5).is_none(), "no such hunk");
    let new_file = Review::new(
        "a..b",
        "diff --git a/n.txt b/n.txt\nnew file mode 100644\n--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,1 @@\n+hi\n",
    );
    assert!(
        new_file
            .hunk_patch(0, 0)
            .unwrap()
            .starts_with("--- /dev/null\n+++ b/n.txt\n")
    );
}

const NO_NL: &str = "diff --git a/n.txt b/n.txt\n--- a/n.txt\n+++ b/n.txt\n@@ -1,2 +1,2 @@\n keep\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n";

#[test]
fn no_newline_markers_are_kept_rendered_and_patched() {
    let review = Review::new("a..b", NO_NL);
    let l = &review.files[0].hunks[0].lines;
    assert_eq!(
        l.iter().map(|x| x.no_newline).collect::<Vec<_>>(),
        [false, true, true]
    );
    let out = review.render();
    assert_eq!(out.text.lines().count(), out.targets.len());
    assert_eq!(out.text.matches("No newline at end of file").count(), 2);
    let patch = review.hunk_patch(0, 0).unwrap();
    assert!(
        patch.ends_with("-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n")
    );
}

#[test]
fn full_patch_holds_every_text_hunk_and_skips_binary() {
    let review = Review::new("stash@{0}", DIFF);
    let patch = review.full_patch().unwrap();
    assert_eq!(
        patch.matches("--- a/src/a.rs").count(),
        1,
        "one header per file"
    );
    assert_eq!(patch.matches("@@ -").count(), 2);
    assert!(!patch.contains("img.png"));
    assert!(Review::new("x", "").full_patch().is_none());
}

#[test]
fn replace_diff_keeps_comments_and_drops_staged_hunks() {
    let mut review = Review::new("a..b", DIFF);
    review.set_comment("src/a.rs", Side::New, 11, "more", "keep me");
    review.replace_diff("diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -10,1 +10,2 @@\n ctx\n+more\n");
    assert_eq!(review.files.len(), 1);
    assert_eq!(review.files[0].hunks.len(), 1);
    assert_eq!(
        review.comment_text("src/a.rs", Side::New, 11),
        Some("keep me")
    );
}

#[test]
fn side_by_side_pairs_removed_with_added_and_aligns_context() {
    let r = Review::new("a..b", DIFF);
    let sbs = r.side_by_side();
    let pairs: Vec<_> = sbs
        .rows
        .iter()
        .filter_map(|row| match &row.kind {
            PaneKind::Pair { left, right } => Some((
                left.as_ref().map(|c| c.text.as_str()),
                right.as_ref().map(|c| c.text.as_str()),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        pairs,
        vec![
            (Some("keep"), Some("keep")),
            (Some("old"), Some("new")),
            (Some("tail"), Some("tail")),
            (Some("ctx"), Some("ctx")),
            (None, Some("more")),
        ]
    );
}

#[test]
fn two_pane_geometry_maps_clicks_and_scrolls() {
    let sbs = Review::new("a..b", DIFF).side_by_side();
    assert_eq!(SideBySide::halves(81), (40, 40));
    assert_eq!(SideBySide::halves(0), (0, 0));
    // The `-old` / `+new` pair: each half maps to its own inline row.
    let i = sbs
        .rows
        .iter()
        .position(|r| matches!(&r.kind, PaneKind::Pair { left: Some(c), .. } if c.text == "old"))
        .unwrap();
    let (a, b) = (
        sbs.inline_at(i, Half::Left).unwrap(),
        sbs.inline_at(i, Half::Right).unwrap(),
    );
    assert_eq!(b, a + 1);
    let out = Review::new("a..b", DIFF).render();
    assert!(matches!(
        out.targets[a],
        Target::Line {
            side: Side::Old,
            ..
        }
    ));
    assert!(matches!(
        out.targets[b],
        Target::Line {
            side: Side::New,
            ..
        }
    ));
    // A blank side falls back to the other cell.
    let more = sbs.rows.len() - 1;
    assert_eq!(
        sbs.inline_at(more, Half::Left),
        sbs.inline_at(more, Half::Right)
    );
    assert_eq!(sbs.inline_at(sbs.rows.len(), Half::Left), None);
    // top_for_row makes each row the one the view starts at.
    assert_eq!(sbs.top_for_row(0), 0);
    for idx in 0..sbs.rows.len() {
        assert!(sbs.row_for_inline(sbs.top_for_row(idx)) <= idx);
    }
    assert_eq!(sbs.row_for_inline(sbs.top_for_row(i)), i);
}

const LINES: &str =
    "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,4 +1,5 @@ fn f\n a\n-b\n-c\n+B\n+C\n+D\n e\n";

fn pick(lines: &[usize]) -> LineSelection {
    LineSelection {
        file: 0,
        hunk: 0,
        lines: lines.to_vec(),
    }
}

#[test]
fn a_hunk_header_without_start_lines_builds_no_patch() {
    // The start of each side comes from the header; unreadable means no hunk,
    // not a hunk that starts at line 0.
    let mut r = Review::new("r", LINES);
    for file in &mut r.files {
        for hunk in &mut file.hunks {
            hunk.header = "@@ nonsense @@".to_string();
        }
    }
    assert_eq!(
        r.lines_patch(&pick(&[1]), LineMode::Stage),
        Err(SelectError::NoHunk)
    );
}

#[test]
fn staging_lines_keeps_unselected_removals_as_context() {
    let r = Review::new("r", LINES);
    // -b and +B only: -c stays (context), +C and +D are left out.
    let p = r.lines_patch(&pick(&[1, 3]), LineMode::Stage).unwrap();
    assert_eq!(
        p,
        "--- a/f\n+++ b/f\n@@ -1,4 +1,4 @@ fn f\n a\n-b\n c\n+B\n e\n"
    );
    // Everything selected is the hunk itself.
    let all = r
        .lines_patch(&pick(&[1, 2, 3, 4, 5]), LineMode::Stage)
        .unwrap();
    assert_eq!(all, r.hunk_patch(0, 0).unwrap());
}

#[test]
fn discarding_lines_keeps_unselected_additions_as_context() {
    let r = Review::new("r", LINES);
    // Undo only +B: the other additions stay, the removals are not undone.
    let p = r.lines_patch(&pick(&[3]), LineMode::Discard).unwrap();
    assert_eq!(
        p,
        "--- a/f\n+++ b/f\n@@ -1,4 +1,5 @@ fn f\n a\n+B\n C\n D\n e\n"
    );
    let all = r
        .lines_patch(&pick(&[1, 2, 3, 4, 5]), LineMode::Discard)
        .unwrap();
    assert_eq!(all, r.hunk_patch(0, 0).unwrap());
}

#[test]
fn line_patches_handle_whole_file_hunks() {
    let added = "diff --git a/n b/n\n--- /dev/null\n+++ b/n\n@@ -0,0 +1,3 @@\n+x\n+y\n+z\n";
    let r = Review::new("r", added);
    let p = r.lines_patch(&pick(&[1]), LineMode::Stage).unwrap();
    assert_eq!(p, "--- /dev/null\n+++ b/n\n@@ -0,0 +1,1 @@\n+y\n");
    // Discarding one added line of a new file keeps the file.
    let d = r.lines_patch(&pick(&[1]), LineMode::Discard).unwrap();
    assert_eq!(d, "--- a/n\n+++ b/n\n@@ -1,2 +1,3 @@\n x\n+y\n z\n");
    let gone = "diff --git a/g b/g\n--- a/g\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-p\n-q\n";
    let r = Review::new("r", gone);
    // Staging one removal of a deleted file keeps the other as context.
    let p = r.lines_patch(&pick(&[0]), LineMode::Stage).unwrap();
    assert_eq!(p, "--- a/g\n+++ b/g\n@@ -1,2 +1,1 @@\n-p\n q\n");
    // All of them is still the deletion.
    let p = r.lines_patch(&pick(&[0, 1]), LineMode::Stage).unwrap();
    assert_eq!(p, "--- a/g\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-p\n-q\n");
}

#[test]
fn a_missing_final_newline_cannot_be_split_from_its_partner() {
    let d = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n";
    let r = Review::new("r", d);
    // Only +b: -b would stay as context while still carrying the marker.
    assert_eq!(
        r.lines_patch(&pick(&[2]), LineMode::Stage),
        Err(SelectError::NoNewline)
    );
    // Only -b when discarding: +b would stay, which is fine to build (git
    // judges the result), because the marker line itself is selected.
    assert!(r.lines_patch(&pick(&[1]), LineMode::Discard).is_ok());
    // Both together keep the marker with its line.
    let both = r.lines_patch(&pick(&[1, 2]), LineMode::Stage).unwrap();
    assert_eq!(both, r.hunk_patch(0, 0).unwrap());
    assert!(both.contains("\\ No newline at end of file\n"));
}

#[test]
fn select_rows_finds_changed_lines_in_one_hunk() {
    let r = Review::new("r", LINES);
    let out = r.render();
    let row = |s: &str| out.text.lines().position(|l| l == s).unwrap();
    let sel = r.select_rows(&out, row("-b"), row("+C")).unwrap();
    assert_eq!(sel, pick(&[1, 2, 3, 4]));
    // Context and heading rows are ignored; none left is an error.
    assert_eq!(
        r.select_rows(&out, 0, row("-b") - 1),
        Err(SelectError::NoLines)
    );
    assert_eq!(
        r.select_rows(&out, row(" a"), row(" a")),
        Err(SelectError::NoLines)
    );
    let two = Review::new("r", DIFF);
    let out = two.render();
    assert_eq!(
        two.select_rows(&out, 0, out.targets.len() - 1),
        Err(SelectError::SpansHunks)
    );
}

#[test]
fn wrap_text_splits_by_display_width() {
    assert_eq!(wrap_text("", 5), vec![(0, 0)]);
    assert_eq!(wrap_text("abc", 5), vec![(0, 3)]);
    assert_eq!(wrap_text("abcdefgh", 3), vec![(0, 3), (3, 6), (6, 8)]);
    // Wide characters take two columns and are never split.
    assert_eq!(wrap_text("日本語", 5), vec![(0, 2), (2, 3)]);
    // Nothing fits in zero columns: one character per piece.
    assert_eq!(wrap_text("ab", 0), vec![(0, 1), (1, 2)]);
}

#[test]
fn wrapped_rows_are_as_tall_as_their_longer_side() {
    let long = "x".repeat(30);
    let d = format!(
        "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n keep\n-{long}\n+short\n tail\n"
    );
    let sbs = Review::new("r", &d).side_by_side();
    let (l, r) = SideBySide::halves(20); // 9 and 10 columns: 4 and 5 for text
    let heights: Vec<usize> = sbs.rows.iter().map(|row| row.height(l, r)).collect();
    // title, blank-less heading rows are 1; the long pair takes ceil(30/4).
    assert!(heights.contains(&8), "{heights:?}");
    assert_eq!(sbs.row_height(0, 20, false), 1);
    let pair = heights.iter().position(|&h| h == 8).unwrap();
    assert_eq!(sbs.row_height(pair, 20, true), 8);
    // row_at walks lines, last_first fills the view to the end.
    let h = |i: usize| sbs.row_height(i, 20, true);
    assert_eq!(sbs.row_at(pair, 0, h), Some((pair, 0)));
    assert_eq!(sbs.row_at(pair, 7, h), Some((pair, 7)));
    assert_eq!(sbs.row_at(pair, 8, h), Some((pair + 1, 0)));
    assert_eq!(sbs.row_at(0, 10_000, h), None);
    assert_eq!(sbs.last_first(100, h), 0);
    let lf = sbs.last_first(9, h);
    assert!((lf..sbs.rows.len()).map(h).sum::<usize>() <= 9);
    assert!(lf == 0 || (lf - 1..sbs.rows.len()).map(h).sum::<usize>() > 9);
    // The view keeps a tall cursor row in sight.
    let cursor = sbs.rows[pair].last;
    let first = sbs.view_start(0, cursor, 9, h);
    assert!((first..=pair).map(h).sum::<usize>() <= 9);
    assert!(first <= pair);
}

#[test]
fn paired_lines_carry_word_level_marks() {
    let d = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n keep\n-the quick fox\n+the slow fox\n x\n";
    let sbs = Review::new("r", d).side_by_side();
    let (l, r) = sbs
        .rows
        .iter()
        .find_map(|row| match &row.kind {
            PaneKind::Pair {
                left: Some(l),
                right: Some(r),
            } if l.kind == LineKind::Removed => Some((l.clone(), r.clone())),
            _ => None,
        })
        .unwrap();
    // "quick" is chars 4..9 of the old line, "slow" 4..8 of the new one.
    assert_eq!(l.marks, vec![(4, 9)]);
    assert_eq!(r.marks, vec![(4, 8)]);
    // Context cells and lines that differ completely carry none.
    let whole = Review::new("r", DIFF).side_by_side();
    for row in &whole.rows {
        if let PaneKind::Pair { left, right } = &row.kind {
            for c in [left, right].into_iter().flatten() {
                assert!(c.marks.is_empty(), "{c:?}");
            }
        }
    }
    // An unpaired addition has no counterpart to differ from.
    let extra = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,1 +1,2 @@\n a\n+b\n";
    let rows = Review::new("r", extra).side_by_side().rows;
    assert!(rows.iter().all(|r| !matches!(&r.kind,
        PaneKind::Pair { right: Some(c), .. } if !c.marks.is_empty())));
}

#[test]
fn side_by_side_leaves_blank_cells_for_uneven_runs() {
    let diff = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,3 +1,1 @@\n-a\n-b\n-c\n+x\n";
    let sbs = Review::new("r", diff).side_by_side();
    let pairs: Vec<_> = sbs
        .rows
        .iter()
        .filter_map(|row| match &row.kind {
            PaneKind::Pair { left, right } => Some((
                left.as_ref().map(|c| c.number),
                right.as_ref().map(|c| c.number),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        pairs,
        vec![(Some(1), Some(1)), (Some(2), None), (Some(3), None)]
    );
}

#[test]
fn side_by_side_rows_index_the_inline_buffer() {
    let mut r = Review::new("a..b", DIFF);
    r.set_comment("src/a.rs", Side::New, 2, "new", "why?");
    r.set_comment("src/a.rs", Side::Old, 2, "old", "gone?");
    let out = r.render();
    let sbs = r.side_by_side();
    for row in &sbs.rows {
        assert!(row.first <= row.last && row.last < out.targets.len());
        match &row.kind {
            PaneKind::Heading => assert!(matches!(
                out.targets[row.first],
                Target::None | Target::File(_) | Target::Hunk(..)
            )),
            PaneKind::Comment => {
                assert!(matches!(out.targets[row.first], Target::Comment(_)));
                assert_eq!(out.text.lines().nth(row.first), Some(row.text.as_str()));
            }
            PaneKind::Pair { .. } => {
                assert!(matches!(out.targets[row.first], Target::Line { .. }));
            }
        }
    }
    assert_eq!(
        sbs.rows
            .iter()
            .filter(|r| r.kind == PaneKind::Comment)
            .count(),
        2
    );
    assert_eq!(sbs.row_for_inline(0), 0);
    let hunk_row = out.hunk_rows()[1];
    let at = sbs.row_for_inline(hunk_row);
    assert_eq!(sbs.rows[at].first, hunk_row);
}

#[test]
fn patch_counts_name_hunks_and_files() {
    assert_eq!(Review::new("a..b", DIFF).patch_counts(), (2, 1));
    let none = Review::new(
        "a..b",
        "diff --git a/i b/i\nBinary files a/i and b/i differ\n",
    );
    assert_eq!(none.patch_counts(), (0, 0));
}

#[test]
fn side_by_side_renders_comments_attached_to_context_lines() {
    let mut r = Review::new("a..b", DIFF);
    r.set_comment("src/a.rs", Side::New, 1, "ctx", "context note");
    let sbs = r.side_by_side();
    let comments: Vec<&str> = sbs
        .rows
        .iter()
        .filter(|row| row.kind == PaneKind::Comment)
        .map(|row| row.text.as_str())
        .collect();
    assert!(
        comments.iter().any(|c| c.contains("context note")),
        "expected context-line comment in {comments:?}"
    );
    // Side-by-side boundary guards: out-of-range inline row, cursor above top, zero height, out-of-range row.
    assert_eq!(sbs.row_for_inline(usize::MAX), sbs.rows.len() - 1);
    assert_eq!(sbs.view_start(usize::MAX, 0, 5, |_| 1), 0);
    assert_eq!(sbs.view_start(0, 0, 0, |_| 1), 0);
    assert_eq!(sbs.top_for_row(usize::MAX), sbs.rows.last().unwrap().last);
    // Empty export when there are no comments, plus parser edge lines (preamble, no-newline, comment between -/+).
    let clean = Review::new("a..b", DIFF);
    assert!(clean.to_markdown().contains("No comments."));
    let quirky = "preamble before diff\ndiff --git a/q b/q\nstray before hunk\n--- a/q\n+++ b/q\n@@ -1,2 +1,2 @@\n\\ No newline at end of file\n+added_first\n-old\n\\ No newline at end of file\n+new\n?unknown\n";
    let mut rq = Review::new("a..b", quirky);
    rq.set_comment("q", Side::Old, 1, "", "old note");
    let sbs2 = rq.side_by_side();
    assert!(sbs2.rows.iter().any(|r| r.kind == PaneKind::Comment));
    assert!(rq.to_markdown().contains("old note"));

    // Synthetic Rendered targets covering orphaned line, mismatched file, and missing line.
    let synthetic = Rendered {
        text: String::new(),
        targets: vec![
            Target::Line {
                file: 0,
                side: Side::New,
                line: 1,
            },
            Target::Hunk(0, 0),
            Target::Line {
                file: 99,
                side: Side::New,
                line: 1,
            },
            Target::Line {
                file: 0,
                side: Side::New,
                line: 9999,
            },
        ],
    };
    assert_eq!(rq.select_rows(&synthetic, 0, 3), Err(SelectError::NoLines));
}
