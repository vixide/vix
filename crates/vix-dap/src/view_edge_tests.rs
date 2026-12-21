//! The identifiers an inline value is looked up by (a mutation pass found
//! the split unchecked).

use super::identifiers;

#[test]
fn identifiers_are_runs_of_letters_digits_underscores_and_dollars() {
    assert_eq!(
        identifiers("let foo_bar = $x1 + y2;"),
        ["let", "foo_bar", "$x1", "y2"]
    );
    assert_eq!(identifiers("a.b(c)"), ["a", "b", "c"]);
    assert_eq!(identifiers("  ;; "), Vec::<&str>::new());
}
