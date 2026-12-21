//! Escapes and terminators a mutation pass found untested.

use super::{parse, parse_with_variables};

fn vars(body: &str) -> String {
    let m: std::collections::BTreeMap<String, String> =
        [("TM_FILENAME", "main.rs"), ("PATH_LIKE", "a/b/c")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
    parse_with_variables(body, &m).text
}

/// Only a terminator, a sigil or a backslash is escaped; any other
/// backslash stays, in placeholders and in choices.
#[test]
fn an_unknown_escape_keeps_its_backslash() {
    assert_eq!(parse(r"${1:a\qb}").text, r"a\qb");
    assert_eq!(parse(r"${1|a\qb,c|}").text, r"a\qb");
}

/// A colon ends a variable's name, not a placeholder's text.
#[test]
fn a_colon_inside_a_placeholder_is_text() {
    assert_eq!(parse("${1:a:b}").text, "a:b");
}

/// In a transform's regex, a brace is a regex character and an escaped
/// dot a literal dot; in its format, an escaped dollar is a dollar.
#[test]
fn transform_segments_keep_regex_escapes() {
    assert_eq!(vars("${PATH_LIKE/c}?/x/}"), "a/b/x");
    assert_eq!(vars(r"${TM_FILENAME/\./_/}"), "main_rs");
    assert_eq!(vars(r"${TM_FILENAME/main/\$/}"), "$.rs");
}

/// Transform options are letters; anything else spoils the transform.
#[test]
fn a_transform_option_that_is_not_a_letter_is_refused() {
    assert_ne!(vars("${TM_FILENAME/main/x/1}"), "x.rs");
}

/// The same holds in a variable conditional: an unknown escape keeps its
/// backslash, and only the `?` form's first branch ends at a colon.
#[test]
fn conditional_text_keeps_unknown_escapes_and_colons() {
    assert_eq!(vars(r"${TM_FILENAME:+a\qb}"), r"a\qb");
    assert_eq!(vars("${TM_FILENAME:+a:b}"), "a:b");
    assert_eq!(vars("${TM_FILENAME:?y:n:o}"), "y");
}
