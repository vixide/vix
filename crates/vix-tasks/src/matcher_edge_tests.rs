//! Edges of the problem matcher a mutation pass found untested.

use super::*;

fn files(text: &str) -> Vec<String> {
    scan(MatcherSpec::Auto, text)
        .into_iter()
        .map(|p| p.file)
        .collect()
}

#[test]
fn a_pseudo_file_has_both_angle_brackets() {
    assert!(is_pseudo_file("<string>"));
    assert!(!is_pseudo_file("<string"));
    assert!(!is_pseudo_file("string>"));
}

#[test]
fn matching_off_finds_nothing_and_line_zero_is_no_location() {
    let line = "src/a.c:3:1: error: bad";
    assert_eq!(files(line), ["src/a.c"]);
    assert_eq!(scan(MatcherSpec::Off, line).len(), 0);
    assert_eq!(files("src/a.c:0:1: error: bad"), Vec::<String>::new());
}

/// An eslint stylish header is an unindented path (a slash, a backslash or a
/// dot) that is not a log line; its rows below take it as their file.
#[test]
fn eslint_headers_are_path_like_lines() {
    let row = "  3:7  error  Unexpected var  no-var";
    for header in ["src/app.js", r"src\app", "app.js"] {
        assert_eq!(files(&format!("{header}\n{row}")), [header], "{header}");
    }
    for not in ["$ npm run lint.x", "[INFO] build/x", "src/a: done"] {
        assert_eq!(
            files(&format!("{not}\n{row}")),
            Vec::<String>::new(),
            "{not}"
        );
    }
    // An indented line or a summary does not change the header.
    let kept = format!("src/app.js\n{row}\n   \n  4:1  error  Other  no-x");
    assert_eq!(
        files(&kept),
        ["src/app.js", "src/app.js"],
        "a blank line keeps the header"
    );
    let reset = format!("src/app.js\n{row}\n\u{2714} done in 1.2s\n  4:1  error  Other  no-x");
    assert_eq!(
        files(&reset),
        ["src/app.js"],
        "after the summary a row has no file"
    );
}

#[test]
fn a_problem_list_with_problems_is_not_empty() {
    let cwd = std::path::PathBuf::from("/w");
    assert!(ProblemList::new(cwd.clone(), Vec::new()).is_empty());
    let some = scan(MatcherSpec::Auto, "src/a.c:3:1: error: bad");
    assert!(!ProblemList::new(cwd, some).is_empty());
}
