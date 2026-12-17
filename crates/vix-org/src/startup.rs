//! What an Org file shows when it opens (T1015): its `#+STARTUP:` visibility,
//! as Emacs Org reads it. `overview` (or `fold`) shows the top-level
//! headlines only, `content` every headline, `showall` (or `nofold`)
//! everything but drawers, and `showeverything` (Org's default, also when no
//! keyword says otherwise) everything; the last of these words wins.

use crate::{fold_ranges, headline_level, line_at};

/// The folds that make an opened Org buffer `text` look as its
/// `#+STARTUP:` visibility asks, as inclusive `(first, last)` line ranges
/// taken from [`fold_ranges`] (so they fold and unfold like any other).
/// `content` folds every headline without child headlines and every drawer, so
/// a parent's own text above its first child stays in view.
#[must_use]
pub fn startup_folds(text: &str) -> Vec<(usize, usize)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut visibility = "showeverything";
    for line in &lines {
        let t = line.trim_start();
        if !t
            .get(..10)
            .is_some_and(|k| k.eq_ignore_ascii_case("#+STARTUP:"))
        {
            continue;
        }
        for word in t.get(10..).unwrap_or_default().split_whitespace() {
            match word {
                "overview" | "fold" => visibility = "overview",
                "content" => visibility = "content",
                "showall" | "nofold" => visibility = "showall",
                "showeverything" => visibility = "showeverything",
                _ => {}
            }
        }
    }
    let ranges = fold_ranges(&lines);
    let is_drawer = |s: usize| headline_level(line_at(&lines, s)).is_none();
    match visibility {
        "overview" => ranges
            .into_iter()
            .filter(|&(s, _)| headline_level(line_at(&lines, s)) == Some(1))
            .collect(),
        "content" => ranges
            .iter()
            .copied()
            .filter(|&(s, e)| {
                is_drawer(s)
                    || !(crate::next(s)..=e).any(|i| headline_level(line_at(&lines, i)).is_some())
            })
            .collect(),
        "showall" => ranges.into_iter().filter(|&(s, _)| is_drawer(s)).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "* A\ntext a\n** A1\n:PROPERTIES:\n:ID: 1\n:END:\nbody\n* B\nb body\n";

    #[test]
    fn startup_words_pick_the_folds() {
        let with = |word: &str| startup_folds(&format!("#+STARTUP: {word}\n{DOC}"));
        assert!(
            with("overview showeverything").is_empty(),
            "a later showeverything undoes overview"
        );
        assert_eq!(
            startup_folds(DOC),
            Vec::new(),
            "Org's default shows everything"
        );
        assert_eq!(
            with("overview"),
            vec![(1, 7), (8, 10)],
            "top-level subtrees"
        );
        assert_eq!(with("fold"), with("overview"));
        assert_eq!(
            with("content"),
            vec![(3, 7), (4, 6), (8, 10)],
            "leaf headlines and drawers"
        );
        assert_eq!(with("showall"), vec![(4, 6)], "drawers only");
        assert_eq!(with("nofold"), with("showall"));
        assert_eq!(with("showeverything"), Vec::new());
        assert_eq!(
            with("overview indent showall"),
            with("showall"),
            "the last word wins"
        );
    }
}
