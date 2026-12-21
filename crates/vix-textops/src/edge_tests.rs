//! Edges of `lib.rs` its own tests did not reach.
//!
//! Mutants found equivalent, so left alone: `rot13`'s uppercase `-` to `+`
//! (`2 * 'A'` is 130, a multiple of 26); `>` to `>=` in the "first unit after
//! the cursor" fallbacks of `transpose_units_at`, `delete_unit_at` and
//! `wrap_paragraph_at` (a unit starting at the cursor already matched); both
//! neighbour checks in `section_units` (a blank line it then misses is
//! trimmed from the section it joins); and `smart_toggle_at`'s `s < e` to
//! `<=` (an empty word matches no pair).

use super::{floor_char_boundary, rot13, section_units};

/// ROT13 turns lower- and uppercase letters and leaves the rest.
#[test]
fn rot13_turns_both_cases() {
    assert_eq!(rot13("Hello, World!"), "Uryyb, Jbeyq!");
    assert_eq!(rot13(&rot13("abc xyz")), "abc xyz");
}

/// Inside a multi-byte character the boundary is its first byte.
#[test]
fn floor_char_boundary_inside_a_character() {
    assert_eq!(floor_char_boundary("aé", 2), 1);
    assert_eq!(floor_char_boundary("aé", 3), 3);
    assert_eq!(floor_char_boundary("aé", 9), 3);
}

/// Two or more blank lines separate sections; both of them are the
/// separator, at the start, in the middle and at the end of the text.
#[test]
fn sections_split_at_two_blank_lines() {
    let chars: Vec<char> = "a\n\n\nb\n\n\n".chars().collect();
    let units = section_units(&chars);
    assert_eq!(
        units,
        [(0, 1), (4, 5)],
        "each section is its own line, no blank one"
    );
    let one: Vec<char> = "a\n\nb".chars().collect();
    assert_eq!(
        section_units(&one).len(),
        1,
        "one blank line is not a separator"
    );
}
