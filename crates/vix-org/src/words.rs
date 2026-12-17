//! Writing statistics (T1017): how many words and characters of prose an
//! Org text holds, and the word goals `#+WORD_GOAL:` and a heading's
//! `WORD_GOAL` property set. Prose is what a reader reads: headline titles
//! (without stars, TODO keyword, priority, statistics cookies or tags) and
//! body text, a link counting as its description (or its target when it has
//! none). Keyword lines (`#+…`), drawers, planning lines, comments, tables
//! and blocks (`#+begin_…` to `#+end_…`) are not prose.

use crate::{headline_level, line_at};

/// The words and characters of some prose.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProseCount {
    /// Words: runs of non-space characters holding a letter or a digit.
    pub words: usize,
    /// Characters of those words and the single spaces between them.
    pub chars: usize,
}

/// `line` with each `[[target][description]]` link as its description, and
/// a `[[target]]` link as its target.
fn without_link_markup(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find("[[") {
        let after = rest.get(open.saturating_add(2)..).unwrap_or_default();
        let Some(close) = after.find("]]") else { break };
        out.push_str(rest.get(..open).unwrap_or_default());
        let inner = after.get(..close).unwrap_or_default();
        out.push_str(inner.split_once("][").map_or(inner, |(_, desc)| desc));
        rest = after.get(close.saturating_add(2)..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// A headline's title: no stars, keyword, priority, statistics cookies or tags.
fn headline_prose(line: &str, level: usize) -> String {
    let sets = crate::todo_meta::keywords::todo_sets("");
    let bare = crate::properties_and_dates::TAGS.replace(line, "");
    let rest = bare.get(level..).unwrap_or_default().trim_start();
    let (_, body) = crate::todo_meta::keywords::split(&sets, rest);
    let body = body
        .strip_prefix("[#")
        .map_or(body, |b| b.get(2..).unwrap_or_default());
    body.split_whitespace()
        .filter(|w| {
            !(w.starts_with('[') && w.ends_with(']') && (w.contains('/') || w.contains('%')))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The prose words and characters of `text` (a file, a subtree, or a
/// selection).
#[must_use]
pub fn prose_count(text: &str) -> ProseCount {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut count = ProseCount::default();
    let mut in_block = false;
    let mut in_drawer = false;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        if in_block {
            in_block = !lower.starts_with("#+end_");
            continue;
        }
        if lower.starts_with("#+begin_") {
            in_block = true;
            continue;
        }
        if in_drawer {
            in_drawer = !lower.eq_ignore_ascii_case(":end:");
            continue;
        }
        if crate::is_drawer_header(t) {
            in_drawer = true;
            continue;
        }
        let prose = if let Some(level) = headline_level(line) {
            headline_prose(line, level)
        } else if t.starts_with("#+")
            || t == "#"
            || t.starts_with("# ")
            || t.starts_with('|')
            || (i
                .checked_sub(1)
                .is_some_and(|p| headline_level(line_at(&lines, p)).is_some())
                && crate::properties_and_dates::is_planning(t))
        {
            continue;
        } else {
            without_link_markup(t)
        };
        let words: Vec<&str> = prose
            .split_whitespace()
            .filter(|w| w.chars().any(char::is_alphanumeric))
            .collect();
        if !words.is_empty() {
            count.words = count.words.saturating_add(words.len());
            let letters: usize = words.iter().map(|w| w.chars().count()).sum();
            let gaps = words.len().saturating_sub(1);
            count.chars = count.chars.saturating_add(letters).saturating_add(gaps);
        }
    }
    count
}

/// The file's `#+WORD_GOAL:`, if it sets one.
#[must_use]
pub fn file_word_goal(text: &str) -> Option<usize> {
    text.lines().find_map(|l| {
        let t = l.trim();
        let rest = t
            .get(..12)
            .filter(|k| k.eq_ignore_ascii_case("#+WORD_GOAL:"))
            .and(t.get(12..))?;
        rest.trim().parse().ok()
    })
}

/// The `WORD_GOAL` property of the headline governing `line`, if it has one
/// in its own drawer.
#[must_use]
pub fn heading_word_goal(text: &str, line: usize) -> Option<usize> {
    let lines: Vec<&str> = text.split('\n').collect();
    let h = crate::headline_nav::governing(&lines, line)?;
    let mut i = crate::next(h);
    if lines
        .get(i)
        .is_some_and(|l| crate::properties_and_dates::is_planning(l))
    {
        i = crate::next(i);
    }
    if !lines
        .get(i)
        .is_some_and(|l| l.trim().eq_ignore_ascii_case(":PROPERTIES:"))
    {
        return None;
    }
    lines
        .iter()
        .skip(crate::next(i))
        .take_while(|l| !l.trim().eq_ignore_ascii_case(":END:"))
        .find_map(|l| {
            let t = l.trim();
            let rest = t
                .get(..11)
                .filter(|k| k.eq_ignore_ascii_case(":WORD_GOAL:"))
                .and(t.get(11..))?;
            rest.trim().parse().ok()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> usize {
        prose_count(text).words
    }

    #[test]
    fn prose_counts_and_what_it_leaves_out() {
        assert_eq!(prose_count("one two"), ProseCount { words: 2, chars: 7 });
        assert_eq!(
            words("* TODO [#A] Write it [1/3] :work:\n"),
            2,
            "title only"
        );
        assert_eq!(
            words("#+title: A long title\nbody text\n"),
            2,
            "keyword lines"
        );
        assert_eq!(
            words("* H\n:PROPERTIES:\n:ID: x y z\n:END:\nbody\n"),
            2,
            "drawers"
        );
        assert_eq!(
            words("* H\nSCHEDULED: <2026-12-14 Mon>\nbody\n"),
            2,
            "planning lines"
        );
        assert_eq!(words("# a comment here\nprose\n"), 1, "comments");
        assert_eq!(words("| a | b |\n|---|\nprose\n"), 1, "tables");
        assert_eq!(
            words("#+begin_src rust\nlet x = 1;\n#+end_src\nprose\n"),
            1,
            "blocks"
        );
        assert_eq!(
            words("see [[https://x.org][the docs]] now\n"),
            4,
            "a link is its description"
        );
        assert_eq!(words("see [[target]]\n"), 2, "or its target");
        assert_eq!(words("- item -- dash\n"), 2, "punctuation is no word");
        // Only a bracketed [n/m] or [n%] word is a cookie: [draft], 1/2, 50% are words.
        assert_eq!(
            words("* Notes [draft] 1/2 50% [1/2] [50%]\n"),
            4,
            "cookies only"
        );
        assert_eq!(
            words("* H\nfirst line\n"),
            3,
            "the body right under a headline"
        );
        assert_eq!(
            words("body\nSCHEDULED: <2026-12-14 Mon>\n"),
            4,
            "planning only after a headline"
        );
        assert_eq!(
            words("#+begin_quote\na b\nc d\n#+end_quote\nprose\n"),
            1,
            "every line of a block"
        );
    }

    #[test]
    fn word_goals() {
        let text =
            "#+WORD_GOAL: 600\n* Chapter\n:PROPERTIES:\n:WORD_GOAL: 250\n:END:\nbody\n* Other\n";
        assert_eq!(file_word_goal(text), Some(600));
        assert_eq!(
            heading_word_goal(text, 5),
            Some(250),
            "from the body of the heading"
        );
        assert_eq!(heading_word_goal(text, 6), None, "another heading has none");
        assert_eq!(file_word_goal("* x\n"), None);
    }
}
