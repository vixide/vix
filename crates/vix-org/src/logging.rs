//! State-change logging (T1010), as Org 9.8.7 writes it (checked with the
//! Emacs golden cases under `logging/`): a keyword marked `!` (or `@`) logs
//! `- State "NEW" from "OLD" [now]` when entered, `/!` when left, newest
//! first after the planning line and property drawer; `#+STARTUP: logdone`
//! stamps `CLOSED:` on entering a done state and takes it off on leaving one;
//! with `#+STARTUP: logdrawer` the state line goes into the entry's
//! `:LOGBOOK:` drawer (made there when missing), newest first.

use super::keywords::{
    is_done, keyword_of, logs_change, startup_logdone, startup_logdrawer, todo_sets,
};
use crate::next;
use crate::properties_and_dates::is_planning;

/// `cycled` (the text after headline `line` of `text` changed keyword) with
/// what Org logs for that change, at time `now` (an Org timestamp body).
pub(crate) fn log_change(text: &str, cycled: &str, line: usize, now: &str) -> String {
    let sets = todo_sets(text);
    let was = text
        .split('\n')
        .nth(line)
        .and_then(|l| keyword_of(&sets, l));
    let mut lines: Vec<String> = cycled.split('\n').map(str::to_string).collect();
    let became = lines
        .get(line)
        .and_then(|l| keyword_of(&sets, l))
        .map(str::to_string);
    let became = became.as_deref();
    let done = |k: Option<&str>| k.is_some_and(|k| is_done(&sets, k));
    let plan = next(line);
    if startup_logdone(text) {
        let planning = lines.get(plan).filter(|l| is_planning(l)).cloned();
        if done(became) && !done(was) {
            let stamp = format!("CLOSED: [{now}]");
            match planning {
                Some(p) => {
                    let indent: String = p.chars().take_while(|c| c.is_whitespace()).collect();
                    if let Some(slot) = lines.get_mut(plan) {
                        *slot = format!("{indent}{stamp} {}", p.trim_start());
                    }
                }
                None => lines.insert(plan.min(lines.len()), stamp),
            }
        } else if done(was)
            && !done(became)
            && let Some(p) = planning
        {
            let kept = without_closed(&p);
            if kept.trim().is_empty() {
                lines.remove(plan);
            } else if let Some(slot) = lines.get_mut(plan) {
                *slot = kept;
            }
        }
    }
    if logs_change(&sets, was, became) {
        let quoted = |k: Option<&str>| k.map_or(String::new(), |k| format!("\"{k}\""));
        let mut at = plan;
        let mut indent = String::new();
        if let Some(p) = lines.get(at).filter(|l| is_planning(l)) {
            indent = p.chars().take_while(|c| c.is_whitespace()).collect();
            at = next(at);
        }
        if line_at_owned(&lines, at).trim() == ":PROPERTIES:" {
            let end = lines.iter().skip(at).position(|l| l.trim() == ":END:");
            at = next(end.map_or(lines.len(), |p| at.saturating_add(p)));
        }
        let state = format!(
            "{indent}- State {:<12} from {:<12} [{now}]",
            quoted(became),
            quoted(was)
        );
        if !startup_logdrawer(text) {
            lines.insert(at.min(lines.len()), state);
        } else if line_at_owned(&lines, at).trim() == ":LOGBOOK:" {
            lines.insert(next(at).min(lines.len()), state);
        } else {
            let at = at.min(lines.len());
            let drawer = [
                format!("{indent}:LOGBOOK:"),
                state,
                format!("{indent}:END:"),
            ];
            lines.splice(at..at, drawer);
        }
    }
    lines.join("\n")
}

/// Line `i` of owned lines, or `""` past the end.
fn line_at_owned(lines: &[String], i: usize) -> &str {
    lines.get(i).map_or("", String::as_str)
}

/// A planning line with its `CLOSED: [...]` stamp taken out.
fn without_closed(planning: &str) -> String {
    let indent: String = planning.chars().take_while(|c| c.is_whitespace()).collect();
    let parts: Vec<&str> = planning.trim().split("CLOSED:").collect();
    let mut rest = parts
        .first()
        .copied()
        .unwrap_or_default()
        .trim()
        .to_string();
    for after in parts.iter().skip(1) {
        let tail = after.trim_start();
        let tail = tail
            .find(']')
            .map_or(tail, |i| tail.get(next(i)..).unwrap_or_default());
        rest = format!("{rest} {}", tail.trim()).trim().to_string();
    }
    format!("{indent}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With `logdone`, going from one done state to another keeps the
    /// `CLOSED:` stamp it has rather than stamping a new one.
    #[test]
    fn a_done_to_done_change_keeps_closed() {
        let text = "#+STARTUP: logdone\n#+TODO: TODO | DONE CANCELLED\n* DONE x\nCLOSED: [2026-12-01 Tue 10:00]\n";
        let out = crate::shift_todo_at(text, 2, "2026-12-14 Mon 09:00", true).unwrap();
        assert!(
            out.contains("* CANCELLED x\nCLOSED: [2026-12-01 Tue 10:00]\n"),
            "{out}"
        );
        assert!(!out.contains("2026-12-14"), "{out}");
    }

    #[test]
    fn closed_comes_off_the_planning_line() {
        assert_eq!(without_closed("CLOSED: [2026-12-13 Sun 10:00]"), "");
        assert_eq!(
            without_closed("  CLOSED: [2026-12-13 Sun 10:00] SCHEDULED: <2026-12-10 Thu>"),
            "  SCHEDULED: <2026-12-10 Thu>"
        );
    }
}
