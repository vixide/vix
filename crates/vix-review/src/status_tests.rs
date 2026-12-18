//! A comment's status after a re-diff (T1055): placed, outdated (its quoted
//! line changed or is ambiguous, but its context is still there) or orphaned
//! (nothing it quoted is left), and each status exported and loaded back.

use super::*;

/// A new file `f` holding `lines`, as `git diff` shows it.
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

fn review_on_c() -> BoundReview {
    let mut r = BoundReview::new("main..feat", &added(&["a", "b", "c", "d"]), Some("r1"));
    r.set_comment("f", Side::New, 3, "about c");
    r
}

#[test]
fn a_moved_line_is_placed_neither_outdated_nor_orphaned() {
    let mut r = review_on_c();
    r.replace_diff(&added(&["x", "a", "b", "c", "d"]), Some("r2"));
    let a = r.anchor(0).unwrap();
    assert_eq!(
        (r.comments[0].line, a.outdated, a.orphaned),
        (4, false, false)
    );
}

#[test]
fn a_changed_line_with_its_context_left_is_outdated() {
    let mut r = review_on_c();
    r.replace_diff(&added(&["a", "b", "C!", "d"]), Some("r2"));
    let a = r.anchor(0).unwrap();
    assert_eq!((a.outdated, a.orphaned), (true, false));
    assert!(r.render().text.contains(">> (outdated) f:3: about c"));
    assert!(
        r.to_markdown()
            .contains("- **Line 3, outdated, written on `r1`**: about c")
    );
}

#[test]
fn nothing_quoted_left_is_orphaned_and_round_trips() {
    let mut r = review_on_c();
    r.replace_diff(&added(&["p", "q"]), Some("r2"));
    let a = r.anchor(0).unwrap();
    assert_eq!((a.outdated, a.orphaned), (true, true));
    assert_eq!(
        r.comment_text("f", Side::New, 3),
        None,
        "never moved to another line"
    );
    assert!(r.render().text.contains(">> (orphaned) f:3: about c"));
    assert!(
        r.to_markdown()
            .contains("- **Line 3, orphaned, written on `r1`**: about c")
    );
    let json = r.to_json();
    assert!(json.contains("\"orphaned\": true"), "{json}");
    let mut back = BoundReview::new("main..feat", &added(&["p", "q"]), Some("r2"));
    assert!(back.load_json(&json));
    assert!(back.anchor(0).unwrap().orphaned);
    // The code coming back places the comment again.
    back.replace_diff(&added(&["a", "b", "c", "d"]), Some("r3"));
    let a = back.anchor(0).unwrap();
    assert_eq!(
        (back.comments[0].line, a.outdated, a.orphaned),
        (3, false, false)
    );
}
