//! Tests for the crate root.

use super::*;

#[test]
fn mode_prefix_round_trips_through_from_input() {
    for mode in [
        Mode::Files,
        Mode::Commands,
        Mode::Buffers,
        Mode::GotoLine,
        Mode::Symbols,
        Mode::WorkspaceSymbols,
    ] {
        assert_eq!(Mode::from_input(&format!("{}abc", mode.prefix())), mode);
    }
    let mut p = Palette::new();
    p.input = "@@foo".into();
    p.selected = 3;
    let m = PaletteMemory::of(&p, false);
    assert_eq!(
        (m.mode, m.query.as_str(), m.selected),
        (Mode::WorkspaceSymbols, "foo", 3)
    );
    assert_eq!(m.input(), "@@foo");
}

/// The pre-optimization implementation, kept as the reference the current
/// one must agree with (see `fuzzy_score_matches_the_reference`); since
/// the first-hour round 3 it also scores a term's best contiguous run and
/// the whole-phrase bonus, naively.
fn reference_score(haystack: &str, query: &str) -> Option<i32> {
    fn term(hay: &[char], needle: &str) -> Option<i32> {
        if needle.is_empty() {
            return Some(0);
        }
        let mut hi = 0usize;
        let mut score = 0i32;
        let mut prev: Option<usize> = None;
        let mut first: Option<usize> = None;
        for nc in needle.chars() {
            let mut found = None;
            while hi < hay.len() {
                let here = hi;
                hi += 1;
                if hay[here] == nc {
                    found = Some(here);
                    break;
                }
            }
            let idx = found?;
            if first.is_none() {
                first = Some(idx);
            }
            if prev.is_some_and(|p| p + 1 == idx) {
                score += 15;
            }
            if idx == 0 || !hay[idx - 1].is_alphanumeric() {
                score += 10;
            }
            prev = Some(idx);
        }
        score -= i32::try_from(first.unwrap_or(0)).unwrap_or(0);
        score -= i32::try_from(hay.len()).unwrap_or(0) / 4;
        // The best contiguous occurrence, scored position by position.
        let needle: Vec<char> = needle.chars().collect();
        let starts = hay
            .len()
            .checked_sub(needle.len())
            .map_or(0, |last| last + 1);
        let run = (0..starts)
            .filter(|&p| hay[p..p + needle.len()] == needle[..])
            .map(|p| {
                let mut s = 0i32;
                for i in 0..needle.len() {
                    if i > 0 {
                        s += 15;
                    }
                    let at = p + i;
                    if at == 0 || !hay[at - 1].is_alphanumeric() {
                        s += 10;
                    }
                }
                s - i32::try_from(p).unwrap_or(0) - i32::try_from(hay.len()).unwrap_or(0) / 4
            })
            .max();
        Some(run.map_or(score, |r| r.max(score)))
    }

    let hay: Vec<char> = haystack.to_lowercase().chars().collect();
    let mut total = 0;
    for t in query.split_whitespace() {
        total += term(&hay, &t.to_lowercase())?;
    }
    let q = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if !q.is_empty() {
        let hs: String = hay.iter().collect();
        if hs == q {
            total += 100;
        } else if hs.starts_with(&q) {
            total += 40;
        } else if hs.contains(&q) {
            total += PHRASE_BONUS;
        }
    }
    Some(total)
}

/// Fixed cases the reference and the current implementation must agree on,
/// including the ones that make the two walks differ if the rewrite is wrong:
/// non-ASCII (byte index != char index), a match at offset 0, punctuation
/// before a match, and a query that is the whole haystack.
#[test]
fn fuzzy_score_matches_the_reference() {
    const CASES: &[(&str, &str)] = &[
        ("Sort Lines", "sl"),
        ("Toggle Spellcheck", "sl"),
        ("crates/vix-editor/src/editor.rs", "edsrc"),
        ("crates/vix-org-table/src/lib.rs", "org tab"),
        ("Ünicode Ärger straße", "üä"),
        ("日本語のファイル.rs", "本語"),
        ("a", "a"),
        ("a-b-c", "abc"),
        ("", ""),
        ("", "x"),
        ("Sort Lines", ""),
        ("Sort Lines", "   "),
        ("sort lines", "sort lines"),
        ("sort lines extra", "sort lines"),
        ("no match here", "zzz"),
        ("Open/PKG0/Mod1/Item12.RS", "pkg mod item"),
        ("README.md", "readme.MD"),
        ("README.md", "READ"),
        ("a b", "a  b"),
        ("Tools › Language Server › Show Server Log", "server log"),
        ("Tools › Insert › Org › Verbatim =", "server log"),
        ("über straße", "straße"),
    ];
    for (haystack, query) in CASES {
        assert_eq!(
            fuzzy_score(haystack, query),
            reference_score(haystack, query),
            "diverged on ({haystack:?}, {query:?})"
        );
    }
}

proptest::proptest! {
    /// Over arbitrary text, the rewrite scores exactly what the reference
    /// scored — same ranking, same matches, same misses.
    #[test]
    fn fuzzy_score_matches_the_reference_for_any_input(
        haystack in ".{0,64}",
        query in ".{0,16}",
    ) {
        proptest::prop_assert_eq!(
            fuzzy_score(&haystack, &query),
            reference_score(&haystack, &query)
        );
    }

    /// The allocation-free ASCII path (T845) agrees with the reference
    /// on mixed-case paths, punctuation and multi-term queries.
    #[test]
    fn ascii_fuzzy_score_matches_the_reference(
        haystack in "[A-Za-z0-9_./ -]{0,48}",
        query in "[A-Za-z0-9_./ -]{0,12}",
    ) {
        proptest::prop_assert_eq!(
            fuzzy_score(&haystack, &query),
            reference_score(&haystack, &query)
        );
    }
}

#[test]
fn from_input_distinguishes_at_and_double_at() {
    let p = Palette::default();
    assert_eq!(p.input, "");
    assert!(fuzzy_score("hello", "hello").unwrap() > fuzzy_score("hello world", "hello").unwrap());
    assert!(matches!(Mode::from_input("@foo"), Mode::Symbols));
    assert!(matches!(Mode::from_input("@@foo"), Mode::WorkspaceSymbols));
    assert!(matches!(Mode::from_input("@@"), Mode::WorkspaceSymbols));
}

#[test]
fn fuzzy_score_matches_like_fuzzy_match() {
    assert!(fuzzy_score("Sort Lines", "sl").is_some());
    assert!(fuzzy_score("Sort Lines", "xz").is_none());
    assert!(fuzzy_score("anything", "").is_some()); // empty query matches
    assert!(fuzzy_match("Sort Lines", "sl"));
    assert!(!fuzzy_match("Sort Lines", "qq"));
}

/// Typing the words of a command finds that command first: "server log"
/// used to rank "Tools › Insert › Org › Verbatim =" (whose scattered
/// letters the greedy walk found earlier) above "Show Server Log", so
/// Enter ran the wrong command and typed into the buffer.
#[test]
fn whole_words_beat_letters_scattered_earlier() {
    let right = fuzzy_score("Tools › Language Server › Show Server Log", "server log").unwrap();
    let wrong = fuzzy_score("Tools › Insert › Org › Verbatim =", "server log").unwrap();
    assert!(right > wrong, "{right} <= {wrong}");
    let right = fuzzy_score("Run › Start", "run start").unwrap();
    let wrong = fuzzy_score("Select: Parameter (Around)", "run start");
    assert!(wrong.is_none_or(|w| right > w));
}

#[test]
fn fuzzy_score_ranks_word_starts_above_mid_word() {
    // "sl" as word-initials of Sort Lines beats the mid-word run in Spellcheck.
    let a = fuzzy_score("Sort Lines", "sl").unwrap();
    let b = fuzzy_score("Toggle Spellcheck", "sl").unwrap();
    assert!(a > b, "word-start match {a} should beat mid-word {b}");
}

#[test]
fn fuzzy_score_prefers_exact_and_prefix() {
    let exact = fuzzy_score("undo", "undo").unwrap();
    let prefix = fuzzy_score("undo selection", "undo").unwrap();
    let scattered = fuzzy_score("under do", "undo").unwrap();
    assert!(exact > prefix, "exact {exact} > prefix {prefix}");
    assert!(
        prefix > scattered,
        "prefix {prefix} > scattered {scattered}"
    );
}

#[test]
fn query_strips_the_right_prefix_width() {
    let mut p = Palette::new();
    p.input = "@@Widget".into();
    assert!(matches!(p.mode(), Mode::WorkspaceSymbols));
    assert_eq!(p.query(), "Widget");
    p.input = "@local".into();
    assert!(matches!(p.mode(), Mode::Symbols));
    assert_eq!(p.query(), "local");
}

#[test]
fn parse_path_target_splits_path_line_and_column() {
    assert_eq!(
        parse_path_target("src/lib.rs:12:5"),
        ("src/lib.rs".to_string(), Some((12, 5)))
    );
    assert_eq!(
        parse_path_target("src/lib.rs:12"),
        ("src/lib.rs".to_string(), Some((12, 1)))
    );
    assert_eq!(
        parse_path_target("src/lib.rs"),
        ("src/lib.rs".to_string(), None)
    );
}

#[test]
fn parse_path_target_keeps_a_windows_drive_letter_out_of_the_split() {
    // T547: a real Windows CI run found `splitn(3, ':')` alone treated
    // the drive letter's own colon as the path:line separator, parsing
    // `C:\src\lib.rs:12` as path "C", line "\src\lib.rs:12" (not a
    // number, so no target at all) instead of the intended path/line.
    assert_eq!(
        parse_path_target(r"C:\src\lib.rs:12:5"),
        (r"C:\src\lib.rs".to_string(), Some((12, 5)))
    );
    assert_eq!(
        parse_path_target(r"C:\src\lib.rs:12"),
        (r"C:\src\lib.rs".to_string(), Some((12, 1)))
    );
    assert_eq!(
        parse_path_target(r"C:\src\lib.rs"),
        (r"C:\src\lib.rs".to_string(), None)
    );
    // Forward-slash form (also valid on Windows) works the same way.
    assert_eq!(
        parse_path_target("C:/src/lib.rs:12"),
        ("C:/src/lib.rs".to_string(), Some((12, 1)))
    );
    // A relative path that merely starts with a letter isn't mistaken
    // for a drive prefix -- there's no `:` right after the first char.
    assert_eq!(
        parse_path_target("a.rs:3"),
        ("a.rs".to_string(), Some((3, 1)))
    );
}
