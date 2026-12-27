//! Carets on the occurrences of a text: `Ctrl+D` and its skip and take-back,
//! and Select All Occurrences. A word grown from a bare cursor matches whole
//! words only, for as long as the carets the search left are unchanged (T1124).

use super::{Caret, add_or, sub_or};
use crate::editor::Editor;
use crate::selection::Selection;

impl Editor {
    /// Give the primary caret a selection to search for: keep a non-empty
    /// selection, else select the word at the cursor. Returns the selected
    /// range, or `None` when there is no word there.
    fn ensure_word_selection(&mut self) -> Option<(usize, usize)> {
        if self.selection.is_none_or(|s| s.is_empty()) {
            let (s, e, _) = self.word_at(self.cursor)?;
            self.selection = Some(Selection::new(s, e));
            self.cursor = e;
        }
        let sel = self.selection?;
        (sel.end > sel.start).then_some((sel.start, sel.end))
    }

    /// Whether an occurrence search from here matches whole words only: the
    /// selection is about to be grown from a bare cursor, or was by the
    /// search that last set these carets (T1124). A hand-made selection
    /// matches anywhere.
    fn searches_whole_words(&self) -> bool {
        self.selection.is_none_or(|s| s.is_empty())
            || self.word_search.as_ref().is_some_and(|(revision, carets)| {
                *revision == self.code_ref().revision() && *carets == self.gather()
            })
    }

    /// Remember that a whole-word search left the carets as they are now.
    fn remember_word_search(&mut self, whole: bool) {
        self.word_search = whole.then(|| (self.code_ref().revision(), self.gather()));
    }

    /// `Ctrl+D`: select the next occurrence of the current selection (or the word
    /// at the cursor) and add it as a new caret, which becomes primary. The
    /// search runs forward from the newest caret, wraps, and passes over the
    /// text other carets hold, so repeated presses reach every match. A word
    /// grown from a bare cursor matches whole words only.
    pub fn add_next_occurrence(&mut self) {
        let whole = self.searches_whole_words();
        let Some((s, e)) = self.ensure_word_selection() else {
            return;
        };
        // Compared as `char` vectors (not bytes) so offsets are char indices,
        // the unit every caret position uses. O(buffer) per call, fine for an
        // interactive command.
        let needle: Vec<char> = self.get_content_slice(s, e).chars().collect();
        let hay: Vec<char> = self.get_content().chars().collect();
        let held = self.caret_selections();
        let next = next_free(&hay, &needle, e, whole, &held)
            .or_else(|| next_free(&hay, &needle, 0, whole, &held));
        if let Some(start) = next {
            let end = add_or(start, needle.len(), usize::MAX);
            // Demote the current primary to an extra caret; promote the match.
            self.carets.push(Caret {
                pos: self.cursor,
                anchor: self.primary_anchor(),
            });
            self.cursor = end;
            self.selection = Some(Selection::new(start, end));
        }
        self.remember_word_search(whole);
    }

    /// Skip the newest match: move the primary caret's selection to the next
    /// occurrence of its text (`forward`) or the previous one, wrapping around
    /// the buffer and passing over ranges another caret already holds. With
    /// no selection it first selects the word at the cursor. No-op when there
    /// is no other free occurrence.
    pub fn skip_occurrence(&mut self, forward: bool) {
        let whole = self.searches_whole_words();
        let Some((s, e)) = self.ensure_word_selection() else {
            return;
        };
        let needle: Vec<char> = self.get_content_slice(s, e).chars().collect();
        let hay: Vec<char> = self.get_content().chars().collect();
        let n = needle.len();
        let taken = self.caret_selections();
        let starts: Vec<usize> = occurrences(&hay, &needle, whole)
            .into_iter()
            .filter(|&st| !taken.contains(&(st, add_or(st, n, usize::MAX))))
            .collect();
        // `st >= e` / `st + n <= s`: strictly past the current match, so the
        // current selection is never re-picked; the `or_else` arms wrap.
        let pick = if forward {
            starts
                .iter()
                .copied()
                .find(|&st| st >= e)
                .or_else(|| starts.iter().copied().find(|&st| st < s))
        } else {
            starts
                .iter()
                .rev()
                .copied()
                .find(|&st| add_or(st, n, usize::MAX) <= s)
                .or_else(|| starts.iter().rev().copied().find(|&st| st > s))
        };
        if let Some(start) = pick {
            self.cursor = add_or(start, n, usize::MAX);
            self.goal_col = None;
            self.selection = Some(Selection::new(start, add_or(start, n, usize::MAX)));
        }
        self.remember_word_search(whole);
    }

    /// Remove the caret added last (the primary), promoting the previous one
    /// to primary. Returns `false`, changing nothing, when there is only one
    /// caret.
    pub fn remove_last_caret(&mut self) -> bool {
        // A whole-word search stays one with its newest match taken back.
        let whole = self.word_search.is_some() && self.searches_whole_words();
        let Some(last) = self.carets.pop() else {
            return false;
        };
        self.cursor = last.pos;
        self.goal_col = None;
        self.selection = last
            .anchor
            .filter(|&a| a != last.pos)
            .map(|a| Selection::from_anchor_and_cursor(a, last.pos));
        self.remember_word_search(whole);
        self.reset_highlight_cache();
        true
    }

    /// Select every occurrence of the current selection (or the word at the
    /// cursor) in the buffer: replace any existing extra carets with one selected
    /// caret per match, the last of which becomes primary. No-op when there is
    /// only a single match. A word grown from a bare cursor matches whole words
    /// only, as for [`Editor::add_next_occurrence`].
    pub fn add_all_occurrences(&mut self) {
        let whole = self.searches_whole_words();
        let Some((s, e)) = self.ensure_word_selection() else {
            return;
        };
        let needle: Vec<char> = self.get_content_slice(s, e).chars().collect();
        let hay: Vec<char> = self.get_content().chars().collect();
        let matches: Vec<(usize, usize)> = occurrences(&hay, &needle, whole)
            .into_iter()
            .map(|st| (st, add_or(st, needle.len(), usize::MAX)))
            .collect();
        let Some((&(last_start, last_end), earlier)) = matches
            .split_last()
            .filter(|(_, earlier)| !earlier.is_empty())
        else {
            self.remember_word_search(whole);
            return;
        };
        self.carets.clear();
        for &(start, end) in earlier {
            self.carets.push(Caret {
                pos: end,
                anchor: Some(start),
            });
        }
        self.cursor = last_end;
        self.selection = Some(Selection::new(last_start, last_end));
        self.remember_word_search(whole);
    }
}

/// First index `>= from` where `needle` occurs in `hay` (by character).
pub(super) fn find_from(hay: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    // Naive scan: needles here are a selected word or short snippet. The
    // `needle.len() > hay.len()` guard above keeps the range bound from
    // underflowing.
    let last_start = sub_or(hay.len(), needle.len(), 0);
    (from..=last_start).find(|&i| {
        hay.get(i..add_or(i, needle.len(), usize::MAX))
            .is_some_and(|window| window == needle)
    })
}

/// The buffer revision and the carets a whole-word search left.
pub(crate) type WordSearch = (u64, Vec<(usize, Option<usize>)>);

/// Whether no word character touches `hay[start..end]` from outside.
fn stands_alone(hay: &[char], start: usize, end: usize) -> bool {
    let word = |i: usize| hay.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
    !start.checked_sub(1).is_some_and(word) && !word(end)
}

/// The first occurrence of `needle` at or after `from` that no range in `held`
/// overlaps and, with `whole`, that is a whole word.
fn next_free(
    hay: &[char],
    needle: &[char],
    from: usize,
    whole: bool,
    held: &[(usize, usize)],
) -> Option<usize> {
    let mut at = from;
    loop {
        let start = find_from(hay, needle, at)?;
        let end = add_or(start, needle.len(), usize::MAX);
        let free = held.iter().all(|&(s, e)| end <= s || start >= e);
        if free && (!whole || stands_alone(hay, start, end)) {
            return Some(start);
        }
        at = add_or(start, 1, usize::MAX);
    }
}

/// Every non-overlapping occurrence of `needle` in `hay`, as start indices;
/// with `whole`, only the whole words.
fn occurrences(hay: &[char], needle: &[char], whole: bool) -> Vec<usize> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(start) = next_free(hay, needle, from, whole, &[]) {
        out.push(start);
        from = add_or(start, needle.len(), usize::MAX);
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::editor::Editor;

    fn ed(text: &str, cursor: usize) -> Editor {
        let mut e = Editor::new("text", text, Vec::new()).unwrap();
        e.set_cursor(cursor);
        e
    }

    fn selections(e: &Editor) -> Vec<(usize, usize)> {
        let mut got = e.caret_selections();
        got.sort_unstable();
        got
    }

    /// T1124: from any starting match, repeated presses reach them all.
    #[test]
    fn ctrl_d_reaches_every_match_from_any_start() {
        for start in [0, 3, 6] {
            let mut e = ed("ab ab ab", start);
            for _ in 0..5 {
                e.add_next_occurrence();
            }
            assert_eq!(selections(&e), [(0, 2), (3, 5), (6, 8)], "from {start}");
        }
    }

    /// T1124: the next match is searched from the newest caret, passing over
    /// held ones.
    #[test]
    fn ctrl_d_searches_from_the_newest_caret() {
        let mut e = ed("ab ab ab ab", 9);
        e.add_next_occurrence(); // the last, and the first after wrapping
        e.add_next_occurrence(); // then the second, not the first again
        assert_eq!(selections(&e), [(0, 2), (3, 5), (9, 11)]);
        assert_eq!(e.get_cursor(), 5, "the newest is primary");
    }

    /// T1124: a selection grown from a bare cursor matches whole words only.
    #[test]
    fn a_word_grown_from_the_cursor_matches_whole_words() {
        let text = "id width id_x (id)";
        let want = [(0, 2), (15, 17)];
        let mut e = ed(text, 0);
        e.add_next_occurrence();
        e.add_next_occurrence();
        e.add_next_occurrence();
        assert_eq!(selections(&e), want, "Ctrl+D");
        let mut e = ed(text, 1);
        e.add_all_occurrences();
        assert_eq!(selections(&e), want, "Select All Occurrences");
        // Removing the newest caret keeps the whole-word match.
        let mut e = ed("id width id id", 0);
        e.add_next_occurrence();
        e.add_next_occurrence();
        e.add_next_occurrence();
        assert!(e.remove_last_caret());
        e.add_next_occurrence();
        assert_eq!(selections(&e), [(0, 2), (9, 11), (12, 14)]);
        // Skip also passes over the partial word.
        let mut e = ed("id id width id", 0);
        e.add_next_occurrence();
        e.skip_occurrence(true);
        assert_eq!(selections(&e), [(0, 2), (12, 14)]);
    }

    /// T1124: a hand-made selection matches anywhere.
    #[test]
    fn a_hand_made_selection_matches_inside_words() {
        let mut e = ed("id width id", 0);
        e.set_selection_range(0, 2);
        e.add_next_occurrence();
        assert_eq!(selections(&e), [(0, 2), (4, 6)]);
        let mut e = ed("id width id", 0);
        e.set_selection_range(0, 2);
        e.add_all_occurrences();
        assert_eq!(selections(&e), [(0, 2), (4, 6), (9, 11)]);
        // A new hand-made selection ends the whole-word match.
        let mut e = ed("id width id", 0);
        e.add_next_occurrence();
        e.clear_carets();
        e.set_selection_range(0, 2);
        e.add_next_occurrence();
        assert_eq!(selections(&e), [(0, 2), (4, 6)]);
    }
}
