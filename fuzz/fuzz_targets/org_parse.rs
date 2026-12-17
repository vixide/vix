#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        // The host's Org settings (T1010) come from the input too: its first
        // line is the default keyword sets, its length picks the logging
        // defaults, so every invariant below holds under any of them.
        let first = s.lines().next().unwrap_or_default();
        vix_org::set_default_todo_keywords(Some(first));
        vix_org::set_default_logging(first.len() % 2 == 0, first.len() % 3 == 0);
        let lines: Vec<&str> = s.lines().collect();
        // Fold ranges are inside the buffer and span at least two lines.
        for (first, last) in vix_org::fold_ranges(&lines) {
            assert!(
                first < last && last < lines.len(),
                "({first}, {last}) of {}",
                lines.len()
            );
        }
        let split: Vec<&str> = s.split('\n').collect();
        // #+STARTUP folds (T1015) are folds the buffer offers.
        let offered = vix_org::fold_ranges(&split);
        for fold in vix_org::startup_folds(s) {
            assert!(offered.contains(&fold), "{fold:?} is a fold range");
        }
        for line in 0..lines.len().min(16) {
            if let Some((start, end)) = vix_org::subtree_range(&lines, line) {
                assert!(start == line && end > start && end <= lines.len());
            }
            if let Some((start, end)) = vix_org::drawer_range(&lines, line) {
                assert!(start == line && end > start && end < lines.len());
            }
            // Promoting takes one star off the headline and keeps the line
            // count. (Demoting it back need not restore the text: a promoted
            // headline can adopt its next sibling.)
            if let Some(p) = vix_org::promote(s, line) {
                let after: Vec<&str> = p.split('\n').collect();
                assert_eq!(after.len(), split.len());
                assert_eq!(
                    vix_org::headline_level(after[line]).map(|l| l + 1),
                    vix_org::headline_level(split[line])
                );
            }
            // Demoting keeps the subtree's boundaries, so promoting undoes it:
            // every line's level comes back and text that is not a headline is
            // untouched. (Headlines can differ in their tags' alignment, which
            // both realign, as Org does.)
            if let Some(d) = vix_org::demote(s, line) {
                assert_eq!(d.split('\n').count(), split.len());
                let back = vix_org::promote(&d, line).expect("a demoted subtree promotes");
                for (a, b) in split.iter().zip(back.split('\n')) {
                    let level = vix_org::headline_level(a);
                    assert_eq!(level, vix_org::headline_level(b));
                    if level.is_none() {
                        assert_eq!(*a, b);
                    }
                }
            }
            // A keyword step (T1010: S- and C-S-arrows, with repeats and
            // logging) keeps the headline a headline and never removes lines.
            for forward in [true, false] {
                let now = "2026-12-14 Mon 09:00";
                for stepped in [
                    vix_org::shift_todo_at(s, line, now, forward),
                    vix_org::switch_todo_set_at(s, line, now, forward),
                ]
                .into_iter()
                .flatten()
                {
                    let after: Vec<&str> = stepped.split('\n').collect();
                    assert!(
                        after.len() >= split.len(),
                        "a keyword step never removes lines"
                    );
                    assert!(vix_org::headline_level(after[line]).is_some());
                }
            }
            // Cycling a TODO state rewrites that one line only.
            if let Some(c) = vix_org::cycle_todo(s, line) {
                let after: Vec<&str> = c.split('\n').collect();
                assert_eq!(after.len(), split.len());
                for (i, (a, b)) in split.iter().zip(&after).enumerate() {
                    if i != line {
                        assert_eq!(a, b);
                    }
                }
                assert!(vix_org::headline_level(after[line]).is_some());
            }
        }
        // Sparse trees (TODO, text match and tag match, the queries taken from
        // the input's second line) fold whole subtrees: each fold starts on a
        // headline, stays inside the buffer, and comes after the previous one.
        let query = s.lines().nth(1).unwrap_or_default();
        for folds in [
            vix_org::todo_tree_folds(s),
            vix_org::occur_folds(s, query),
            vix_org::tags_tree_folds(s, query),
        ] {
            let mut end = None;
            for (first, last) in folds {
                assert!(first <= last && last < split.len(), "({first}, {last})");
                assert!(vix_org::headline_level(split[first]).is_some());
                assert!(end.is_none_or(|e| first > e), "folds overlap");
                end = Some(last);
            }
        }
        // Prose (T1017) is never longer than the text (a link's description
        // is inside it), and a word goal from the file or a heading never
        // panics.
        let prose = vix_org::prose_count(s);
        assert!(prose.chars <= s.chars().count());
        assert!(prose.words == 0 || prose.chars >= prose.words);
        let _ = vix_org::file_word_goal(s);
        for line in 0..split.len().min(32) {
            let _ = vix_org::heading_word_goal(s, line);
        }
    }
});
