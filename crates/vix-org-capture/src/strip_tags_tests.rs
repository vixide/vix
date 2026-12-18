//! `strip_tags`: a headline's trailing tags come off when matching it as a
//! capture target.

use super::strip_tags;

/// Including Org's `@#%` tag characters; a title that only ends in a
/// colon-bearing word keeps it.
#[test]
fn tags_come_off_headline_titles() {
    assert_eq!(strip_tags("Errand :@home:"), "Errand");
    assert_eq!(strip_tags("Work :a_b:c#1:50%:"), "Work");
    assert_eq!(strip_tags("Ratio :1-2:"), "Ratio :1-2:");
    assert_eq!(strip_tags("Bare ::"), "Bare ::");
    assert_eq!(strip_tags("Note: x"), "Note: x");
}
