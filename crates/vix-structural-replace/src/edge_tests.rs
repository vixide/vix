//! Edge cases a mutation pass (`cargo mutants`) found untested: string
//! literals in every quote style are one token, a bare `$` and a `$` before
//! a digit are literal text, an empty `$$` capture sits where the group
//! closes, and the compile error's text. (Several loop guards, `< len` as
//! `<= len`, survive: past the end the next character is `None` and the
//! loop stops all the same; so does `find_all`'s `end_idx > i` as `>=`, since
//! a match that takes no token can only start at the first one, where the
//! fallback gives the same end.)

use super::*;

fn spans(pattern: &str, source: &str) -> Vec<(usize, usize)> {
    Pattern::compile(pattern)
        .unwrap()
        .find_all(source)
        .iter()
        .map(|m| (m.start, m.end))
        .collect()
}

#[test]
fn a_string_literal_in_any_quote_is_one_token() {
    for quoted in ["\"x y\"", "'x y'", "`x y`"] {
        let source = format!("f({quoted})");
        let hits = Pattern::compile("f($S)").unwrap().find_all(&source);
        assert_eq!(hits.len(), 1, "{quoted}");
        let (a, b) = hits[0].captures[0].1;
        assert_eq!(&source[a..b], quoted);
    }
}

#[test]
fn a_bare_dollar_and_a_dollar_digit_are_literal() {
    assert_eq!(spans("a $ b", "x a $ b y"), [(2, 7)]);
    assert_eq!(spans("$1", "cost $1 now"), [(5, 7)]);
    assert_eq!(spans("a $ b", "a + b"), Vec::new());
}

#[test]
fn an_empty_multi_hole_capture_sits_where_the_group_closes() {
    let source = "f( )";
    let hits = Pattern::compile("f($$A)").unwrap().find_all(source);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].captures[0].1, (3, 3));
}

#[test]
fn the_compile_error_says_the_pattern_is_empty() {
    assert_eq!(CompileError::Empty.to_string(), "empty pattern");
}
