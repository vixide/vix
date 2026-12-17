//! Keyword sets (T1010): the `#+TODO`, `#+SEQ_TODO` and `#+TYP_TODO`
//! lines of a file, read as Org 9.8.7 reads them (checked
//! with Emacs golden cases). Each line is one set: its words before `|` are
//! the not-done states and those after are done states (with no `|`, the
//! last word is the done state); a `(t!)`-style suffix is a fast-selection
//! key and logging markers, not part of the keyword. A file with no such
//! line has Org's default set, [`DEFAULT_SET`].

/// The set a file has when it declares none, as Org's default
/// `org-todo-keywords` gives it.
pub(crate) const DEFAULT_SET: &str = "TODO | DONE";

thread_local! {
    /// The sets a file without `#+TODO` lines gets on this thread, as Org's
    /// `org-todo-keywords` variable sets them; `None` is [`DEFAULT_SET`].
    static DEFAULT_SETS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Set the keyword sets a file that declares none gets, on the calling
/// thread (the host's `org_todo_keywords` setting): Org's syntax, such as
/// `TODO NEXT(n) | DONE CANCELLED(c@)`, several sets separated by `;`. An
/// empty or unparsable spec, or `None`, goes back to `TODO | DONE`. A file's
/// own keyword lines (`#+TODO`, `#+SEQ_TODO`, `#+TYP_TODO`) always win.
pub fn set_default_todo_keywords(spec: Option<&str>) {
    let spec = spec
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    DEFAULT_SETS.with(|d| *d.borrow_mut() = spec);
}

/// The sets a file without keyword lines has.
fn default_sets() -> Vec<TodoSet> {
    let sets: Vec<TodoSet> = DEFAULT_SETS.with(|d| {
        d.borrow().as_deref().map_or_else(Vec::new, |spec| {
            spec.split(';')
                .filter_map(|s| TodoSet::parse(s, false))
                .collect()
        })
    });
    if sets.is_empty() {
        TodoSet::parse(DEFAULT_SET, false).into_iter().collect()
    } else {
        sets
    }
}

/// One keyword set: its states in order, and how many lead before the done
/// ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TodoSet {
    /// The keywords, not-done first, in the order they cycle.
    pub(crate) states: Vec<String>,
    /// How many of `states` are not done.
    pub(crate) open: usize,
    /// Per state: whether entering it logs a state line (a `!` or `@` before
    /// any `/` in its `(…)` marker; `@` is logged without its note for now).
    pub(crate) enter_log: Vec<bool>,
    /// Per state: whether leaving it logs one (a `!` or `@` after the `/`).
    pub(crate) leave_log: Vec<bool>,
    /// A `#+TYP_TODO` set (people or kinds, not steps): a repeated task
    /// goes back to the state it had, not to the set's first one.
    pub(crate) typed: bool,
}

impl TodoSet {
    /// Parse the words of one keyword line, after its `#+…:` key.
    fn parse(words: &str, typed: bool) -> Option<Self> {
        let mut states = Vec::new();
        let (mut enter_log, mut leave_log) = (Vec::new(), Vec::new());
        let mut open = None;
        for word in words.split_whitespace() {
            if word == "|" {
                open.get_or_insert(states.len());
                continue;
            }
            let (name, marker) = word.split_once('(').unwrap_or((word, ""));
            if !name.is_empty() {
                let marker = marker.trim_end_matches(')');
                let (enter, leave) = marker.split_once('/').unwrap_or((marker, ""));
                let logs = |m: &str| m.contains(['!', '@']);
                states.push(name.to_string());
                enter_log.push(logs(enter));
                leave_log.push(logs(leave));
            }
        }
        if states.is_empty() {
            return None;
        }
        let open = open.unwrap_or_else(|| states.len().saturating_sub(1));
        Some(Self {
            states,
            open,
            enter_log,
            leave_log,
            typed,
        })
    }
}

/// The keyword sets of `text`, in file order; [`DEFAULT_SET`] when the
/// file declares none.
pub(crate) fn todo_sets(text: &str) -> Vec<TodoSet> {
    sets_from(text.lines())
}

/// Every state `text`'s sets name, set by set.
pub(crate) fn all_states(text: &str) -> Vec<String> {
    todo_sets(text).into_iter().flat_map(|s| s.states).collect()
}

/// [`todo_sets`] of a buffer already split into lines.
pub(crate) fn sets_of_lines(lines: &[&str]) -> Vec<TodoSet> {
    sets_from(lines.iter().copied())
}

/// The keyword sets the lines declare, or the default set.
fn sets_from<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<TodoSet> {
    let sets: Vec<TodoSet> = lines
        .filter_map(|l| {
            let t = l.trim_start();
            let (key, rest) = t.split_once(':')?;
            let key = key.to_ascii_uppercase();
            matches!(key.as_str(), "#+TODO" | "#+SEQ_TODO" | "#+TYP_TODO")
                .then(|| TodoSet::parse(rest, key == "#+TYP_TODO"))
                .flatten()
        })
        .collect();
    if sets.is_empty() {
        default_sets()
    } else {
        sets
    }
}

/// Whether changing from `from` to `to` logs a state line: `to` is a
/// keyword entered with `!`/`@`, or `from` one left with `/!`/`/@`; a change
/// to no keyword is never logged (as Org 9.8.7).
pub(crate) fn logs_change(sets: &[TodoSet], from: Option<&str>, to: Option<&str>) -> bool {
    let flag = |word: Option<&str>, enter: bool| {
        word.and_then(|w| find(sets, w)).is_some_and(|(s, i)| {
            sets.get(s)
                .and_then(|set| {
                    if enter {
                        set.enter_log.get(i)
                    } else {
                        set.leave_log.get(i)
                    }
                })
                .copied()
                .unwrap_or(false)
        })
    };
    to.is_some() && (flag(to, true) || flag(from, false))
}

thread_local! {
    /// The host's `(org-log-done, org-log-into-drawer)` defaults on this
    /// thread, for a file whose `#+STARTUP:` line does not say.
    static DEFAULT_LOGGING: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
}

/// Set, on the calling thread, whether entering a done state stamps
/// `CLOSED:` (`log_done`, Org's `org-log-done`) and whether state lines go
/// into a `:LOGBOOK:` drawer (`into_drawer`, `org-log-into-drawer`) for a
/// file whose `#+STARTUP:` does not say: its `logdone`/`nologdone` and
/// `logdrawer`/`nologdrawer` words win. Both are off until set, as in Org.
pub fn set_default_logging(log_done: bool, into_drawer: bool) {
    DEFAULT_LOGGING.with(|d| d.set((log_done, into_drawer)));
}

/// Whether `text` turns on `org-log-done` with `#+STARTUP: logdone` (a later
/// `nologdone` turns it off again), else the host's default.
pub(crate) fn startup_logdone(text: &str) -> bool {
    startup_flag(
        text,
        "logdone",
        "nologdone",
        DEFAULT_LOGGING.with(|d| d.get().0),
    )
}

/// Whether `text` turns on `org-log-into-drawer` with `#+STARTUP: logdrawer`
/// (a later `nologdrawer` turns it off again), else the host's default.
pub(crate) fn startup_logdrawer(text: &str) -> bool {
    startup_flag(
        text,
        "logdrawer",
        "nologdrawer",
        DEFAULT_LOGGING.with(|d| d.get().1),
    )
}

/// The last of `on` and `off` among the file's `#+STARTUP:` words, or
/// `default` when it has neither.
fn startup_flag(text: &str, on: &str, off: &str, default: bool) -> bool {
    let mut set = default;
    for line in text.lines() {
        let t = line.trim_start();
        if t.get(..10)
            .is_some_and(|k| k.eq_ignore_ascii_case("#+STARTUP:"))
        {
            for word in t.get(10..).unwrap_or_default().split_whitespace() {
                if word == on {
                    set = true;
                } else if word == off {
                    set = false;
                }
            }
        }
    }
    set
}

/// Where `word` is among `sets`: `(set, index)`, the first match winning.
pub(crate) fn find(sets: &[TodoSet], word: &str) -> Option<(usize, usize)> {
    sets.iter()
        .enumerate()
        .find_map(|(s, set)| set.states.iter().position(|k| k == word).map(|i| (s, i)))
}

/// Whether `word` is a done state of one of `sets`.
pub(crate) fn is_done(sets: &[TodoSet], word: &str) -> bool {
    find(sets, word).is_some_and(|(s, i)| sets.get(s).is_some_and(|set| i >= set.open))
}

/// The keyword after `current` when cycling (Org `C-c C-t`): the next state
/// of its own set, nothing after the set's last one, and the first set's
/// first state from nothing.
pub(crate) fn next_state<'a>(sets: &'a [TodoSet], current: Option<&str>) -> Option<&'a str> {
    match current.and_then(|w| find(sets, w)) {
        Some((s, i)) => sets.get(s)?.states.get(crate::next(i)).map(String::as_str),
        None => sets.first()?.states.first().map(String::as_str),
    }
}

/// Split a headline's text after its stars into `(keyword, rest)` by
/// `sets`: the first word when it is a keyword, with the text after it.
pub(crate) fn split<'a>(sets: &[TodoSet], rest: &'a str) -> (Option<&'a str>, &'a str) {
    let end = rest.find(' ').unwrap_or(rest.len());
    let word = rest.get(..end).unwrap_or_default();
    if find(sets, word).is_some() {
        (
            Some(word),
            rest.get(end..)
                .unwrap_or_default()
                .strip_prefix(' ')
                .unwrap_or_default(),
        )
    } else {
        (None, rest)
    }
}

/// The keyword of headline `line` by `sets`, if it has one.
pub(crate) fn keyword_of<'a>(sets: &[TodoSet], line: &'a str) -> Option<&'a str> {
    let stars = crate::headline_level(line)?;
    split(sets, line.get(crate::next(stars)..)?).0
}

/// [`split`] in the shape the priority code wants: the keyword with its
/// trailing space (`""` when there is none) and the text after it.
pub(crate) fn split_spaced<'a>(sets: &[TodoSet], rest: &'a str) -> (&'a str, &'a str) {
    match split(sets, rest) {
        // A bare keyword (`rest == k`) has no space after it: `get` fails, so `rest`.
        (Some(k), body) => (rest.get(..=k.len()).unwrap_or(rest), body),
        (None, body) => ("", body),
    }
}

/// The state of headline `line`: `Some(true)` done, `Some(false)` not done,
/// `None` without a keyword (or off a headline).
pub(crate) fn todo_state(sets: &[TodoSet], line: &str) -> Option<bool> {
    keyword_of(sets, line).map(|k| is_done(sets, k))
}

/// The done state Org's `org-todo 'done` picks for a headline whose keyword
/// is `current`: the first done state of its set (the first set's when it has
/// none).
pub(crate) fn first_done<'a>(sets: &'a [TodoSet], current: Option<&str>) -> Option<&'a str> {
    let set = current.and_then(|k| find(sets, k)).map_or(0, |(s, _)| s);
    let set = sets.get(set)?;
    set.states
        .get(set.open)
        .or_else(|| set.states.last())
        .map(String::as_str)
}

/// `headline` with its keyword (by `sets`) replaced by `keyword`, or
/// `keyword` put before the title when it has none; unchanged off a headline.
pub(crate) fn set_keyword(sets: &[TodoSet], headline: &str, keyword: &str) -> String {
    let Some(stars) = crate::headline_level(headline) else {
        return headline.to_string();
    };
    let (prefix, rest) = headline.split_at(crate::next(stars).min(headline.len()));
    let body = split(sets, rest).1;
    if body.is_empty() {
        format!("{prefix}{keyword}")
    } else {
        format!("{prefix}{keyword} {body}")
    }
}

/// The keyword after (`forward`) or before `current` in all the sets taken as
/// one list, no keyword lying before the first and after the last (Org's
/// `S-Right`/`S-Left`).
pub(crate) fn shift_state<'a>(
    sets: &'a [TodoSet],
    current: Option<&str>,
    forward: bool,
) -> Option<&'a str> {
    let all: Vec<&str> = sets
        .iter()
        .flat_map(|s| s.states.iter().map(String::as_str))
        .collect();
    let at = current.and_then(|k| all.iter().position(|w| *w == k));
    match (at, forward) {
        (None, true) => all.first().copied(),
        (None, false) => all.last().copied(),
        (Some(i), true) => all.get(crate::next(i)).copied(),
        (Some(i), false) => i.checked_sub(1).and_then(|j| all.get(j)).copied(),
    }
}

/// The first keyword of the set after (`forward`) or before `current`'s,
/// wrapping round; from no keyword, the first or the last set's (Org's
/// `C-S-Right`/`C-S-Left`).
pub(crate) fn switch_set<'a>(
    sets: &'a [TodoSet],
    current: Option<&str>,
    forward: bool,
) -> Option<&'a str> {
    let n = sets.len();
    let target = match (current.and_then(|k| find(sets, k)).map(|(s, _)| s), forward) {
        (None, true) => 0,
        (None, false) => n.checked_sub(1)?,
        (Some(s), true) => crate::next(s).checked_rem(n)?,
        (Some(s), false) => s.checked_sub(1).unwrap_or(n.checked_sub(1)?),
    };
    sets.get(target)?.states.first().map(String::as_str)
}

/// `text` with headline `line`'s keyword replaced by what `pick` chooses
/// from the file's sets and the current keyword (none for `None`), its tags
/// aligned again. `None` off a headline.
pub(crate) fn change_keyword(
    text: &str,
    line: usize,
    pick: impl for<'s> Fn(&'s [TodoSet], Option<&str>) -> Option<&'s str>,
) -> Option<String> {
    let sets = todo_sets(text);
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let target = lines.get(line)?;
    let stars = crate::headline_level(target)?;
    let (prefix, rest) = target.split_at_checked(crate::next(stars))?;
    let (current, body) = split(&sets, rest);
    let rewritten = match (pick(&sets, current), body.is_empty()) {
        (Some(k), true) => format!("{prefix}{k}"),
        (Some(k), false) => format!("{prefix}{k} {body}"),
        (None, _) => format!("{prefix}{body}"),
    };
    *lines.get_mut(line)? = crate::realign_tags(&rewritten);
    Some(lines.join("\n"))
}

/// [`crate::cycle_todo`] with the keyword sets `text` declares.
pub(crate) fn cycle_todo(text: &str, line: usize) -> Option<String> {
    change_keyword(text, line, next_state)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The host's logging defaults apply until a `#+STARTUP:` word says
    /// otherwise.
    #[test]
    fn logging_defaults_yield_to_startup_words() {
        assert!(
            !startup_logdone("* x\n") && !startup_logdrawer("* x\n"),
            "off, as in Org"
        );
        set_default_logging(true, true);
        assert!(startup_logdone("* x\n") && startup_logdrawer("* x\n"));
        let off = "#+STARTUP: nologdone nologdrawer\n";
        assert!(
            !startup_logdone(off) && !startup_logdrawer(off),
            "the file wins"
        );
        let done = crate::cycle_todo_at("* TODO x\n", 0, "2026-12-14 Mon 09:00").unwrap();
        assert!(done.contains("CLOSED: [2026-12-14 Mon 09:00]"), "{done}");
        set_default_logging(false, false);
        assert!(!startup_logdone("* x\n"));
    }

    /// Every keyword of every set, set by set; and the spaced split of a
    /// headline that is only a keyword, or a keyword and its text.
    #[test]
    fn all_states_and_the_spaced_split() {
        let text = "#+TODO: A B | C\n#+TYP_TODO: X | Y\n";
        assert_eq!(all_states(text), ["A", "B", "C", "X", "Y"]);
        assert_eq!(all_states(""), ["TODO", "DONE"]);
        let sets = todo_sets(text);
        assert_eq!(split_spaced(&sets, "B"), ("B", ""));
        assert_eq!(split_spaced(&sets, "B task"), ("B ", "task"));
        assert_eq!(split_spaced(&sets, "Bee task"), ("", "Bee task"));
    }

    /// A host's default set applies to a file without keyword lines, the
    /// file's own lines still win, and `None` restores `TODO | DONE`.
    #[test]
    fn the_default_set_is_the_hosts_until_the_file_declares_one() {
        set_default_todo_keywords(Some("TODO NEXT(n!) | DONE CANCELLED; BUG | FIXED"));
        let sets = todo_sets("* TODO x\n");
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0].states, ["TODO", "NEXT", "DONE", "CANCELLED"]);
        assert_eq!(sets[1].states, ["BUG", "FIXED"]);
        assert_eq!(
            todo_sets("#+TODO: A | B\n")[0].states,
            ["A", "B"],
            "the file wins"
        );
        let cycled = crate::cycle_todo_at("* TODO x\n", 0, "2026-12-14 Mon 09:00").unwrap();
        assert!(
            cycled.starts_with("* NEXT x\n"),
            "Cycle TODO steps the host's set: {cycled}"
        );
        set_default_todo_keywords(Some("   "));
        assert_eq!(
            todo_sets("")[0].states,
            ["TODO", "DONE"],
            "an empty spec is the default"
        );
        set_default_todo_keywords(None);
        assert_eq!(todo_sets("")[0].states, ["TODO", "DONE"]);
    }

    #[test]
    fn sets_are_read_as_org_reads_them() {
        let sets =
            todo_sets("#+TODO: TODO(t) NEXT(n!) | DONE(d@/!) CANCELLED\n#+typ_todo: A B\n* x");
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0].states, ["TODO", "NEXT", "DONE", "CANCELLED"]);
        assert_eq!(sets[0].open, 2);
        assert_eq!(
            (sets[1].states.len(), sets[1].open),
            (2, 1),
            "no bar: the last is done"
        );
        assert!(!sets[0].typed && sets[1].typed);
        assert!(is_done(&sets, "CANCELLED") && is_done(&sets, "B") && !is_done(&sets, "NEXT"));
        assert_eq!(
            todo_sets("* plain").first().map(|s| s.states.clone()),
            Some(vec!["TODO".into(), "DONE".into()])
        );
        assert_eq!(
            todo_sets("#+TODO:\n* x").len(),
            1,
            "an empty line declares nothing"
        );
    }

    #[test]
    fn cycling_stays_in_the_keywords_set() {
        let sets = todo_sets("#+TODO: TODO | DONE\n#+TODO: BUG | FIXED");
        assert_eq!(next_state(&sets, None), Some("TODO"));
        assert_eq!(next_state(&sets, Some("BUG")), Some("FIXED"));
        assert_eq!(next_state(&sets, Some("FIXED")), None);
        assert_eq!(split(&sets, "BUG crash"), (Some("BUG"), "crash"));
        assert_eq!(split(&sets, "BUGS crash"), (None, "BUGS crash"));
        assert_eq!(split(&sets, "DONE"), (Some("DONE"), ""));
    }
}
