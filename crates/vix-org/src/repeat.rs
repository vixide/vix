//! Repeating tasks (T1011): marking a task with a `+`, `++` or `.+`
//! repeater done moves it on to its next date, as Org does.

use std::sync::LazyLock;

use regex::Regex;

use super::keywords::{find, is_done, keyword_of, todo_sets};
use super::{headline_level, next, owned_at};

/// An active timestamp with a repeater: date, optional weekday, optional time
/// or time range, the repeater (`+`, `++` or `.+`, a count and a unit),
/// and an optional warning or delay cookie, which is kept as it is.
/// `None` only if the literal fails to compile, which its tests rule out;
/// then no timestamp repeats.
static REPEATING: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"<(\d{4}-\d{2}-\d{2})(?: [A-Za-z]{2,3})?((?: \d{1,2}:\d{2}(?:-\d{1,2}:\d{2})?)?) (\+\+|\.\+|\+)(\d+)([hdwmy])((?: -{1,2}\d+[hdwmy])?)>",
    )
    .ok()
});

/// Day count since 1970-01-01 for `(year, month, day)` where `day` may run
/// past the month's end: the extra days roll into the next month, as Emacs's
/// date arithmetic does (Jan 31 plus one month is Mar 2 or Mar 3).
fn days_rolling(year: i64, month: i64, day: i64) -> Option<i64> {
    let first = vix_civil_date::days_from_civil(year, month, 1)?;
    first.checked_add(day.checked_sub(1)?)
}

/// `days` moved by `n` units (`d`, `w`, `m`, `y`).
fn add_units(days: i64, n: i64, unit: &str) -> Option<i64> {
    match unit {
        "d" => days.checked_add(n),
        "w" => days.checked_add(n.checked_mul(7)?),
        "m" | "y" => {
            let (y, m, d) = vix_civil_date::civil_from_days(days)?;
            let months = if unit == "m" { n } else { n.checked_mul(12)? };
            let zero_based = m.checked_sub(1)?.checked_add(months)?;
            let ny = y.checked_add(zero_based.div_euclid(12))?;
            let nm = zero_based.rem_euclid(12).checked_add(1)?;
            days_rolling(ny, nm, d)
        }
        _ => None,
    }
}

/// The new date of a timestamp dated `days` with repeater `kind` (`+`,
/// `++`, `.+`), `n` and `unit`, done on `today`: `+` adds the
/// interval once; `++` adds it until the date is after today (at least
/// once); `.+` counts it from today.
fn repeat_date(days: i64, kind: &str, n: i64, unit: &str, today: i64) -> Option<i64> {
    match kind {
        "+" => add_units(days, n, unit),
        ".+" => add_units(today, n, unit),
        _ => {
            let mut next = add_units(days, n, unit)?;
            // A bound on the catch-up: one step per interval since the date
            // (at least a day each), so a far-past date cannot loop for ever.
            let steps = today.checked_sub(days)?.max(0).checked_add(2)?;
            for _ in 0..steps {
                if next > today {
                    break;
                }
                next = add_units(next, n, unit)?;
            }
            Some(next)
        }
    }
}

/// Minutes since midnight for `HH:MM`.
fn minutes_of(hhmm: &str) -> Option<i64> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then(|| h.checked_mul(60)?.checked_add(m))?
}

/// `HH:MM` for minutes since midnight.
fn hhmm(minutes: i64) -> String {
    format!(
        "{:02}:{:02}",
        minutes.div_euclid(60),
        minutes.rem_euclid(60)
    )
}

/// An hour repeater (T1011): the timestamp dated `days` at `time` (` HH:MM`
/// or ` HH:MM-HH:MM`) moved by `n` hours as `kind` says, `now` being
/// minutes since the epoch: `+` once, `++` until after now, `.+` from
/// now. A range keeps its length; passing midnight moves the date. `None`
/// for a timestamp without a time.
fn repeat_hours(days: i64, time: &str, kind: &str, n: i64, now: i64) -> Option<(i64, String)> {
    let (start, end) = match time.trim().split_once('-') {
        Some((s, e)) => (minutes_of(s)?, Some(minutes_of(e)?)),
        None => (minutes_of(time)?, None),
    };
    let step = n.checked_mul(60)?;
    let at = days.checked_mul(1440)?.checked_add(start)?;
    let moved = match kind {
        "+" => at.checked_add(step)?,
        ".+" => now.checked_add(step)?,
        _ => {
            let behind = now.checked_sub(at)?.max(0);
            let steps = behind.checked_div(step.max(1))?.checked_add(1)?;
            at.checked_add(step.checked_mul(steps)?)?
        }
    };
    let (new_days, minute) = (moved.div_euclid(1440), moved.rem_euclid(1440));
    let time = match end {
        Some(e) => format!(
            " {}-{}",
            hhmm(minute),
            hhmm(minute.checked_add(e.checked_sub(start)?)?)
        ),
        None => format!(" {}", hhmm(minute)),
    };
    Some((new_days, time))
}

/// [`crate::cycle_todo`], and when that marks a task done whose planning
/// line has a repeating timestamp, Org's repeat instead (T1011): each
/// repeating `SCHEDULED:`/`DEADLINE:` date moves on by its repeater (its
/// weekday rewritten, time, repeater and warning kept), the keyword goes
/// back to `TODO`, `:LAST_REPEAT:` records `now`, and a state line
/// (`- State "DONE" from "TODO" [now]`) is logged under the entry, as
/// Org's default `org-log-repeat` does. `now` is an Org timestamp body,
/// `YYYY-MM-DD Dow HH:MM`. `None` if `line` is not a headline.
///
/// A change that does not repeat is logged as the file's keyword markers
/// and `#+STARTUP: logdone` ask (T1010; see `logging.rs`).
#[must_use]
pub fn cycle_todo_at(text: &str, line: usize, now: &str) -> Option<String> {
    changed_at(text, line, now, &crate::cycle_todo(text, line)?)
}

/// Org `S-Right`/`S-Left` on a headline (`forward` or not): the next or
/// previous keyword in the file's sets taken as one list, crossing from one
/// set to the next, with no keyword before the first and after the last;
/// repeated and logged as [`cycle_todo_at`] does (T1010, as Org 9.8.7).
/// `None` off a headline.
#[must_use]
pub fn shift_todo_at(text: &str, line: usize, now: &str, forward: bool) -> Option<String> {
    let changed = super::keywords::change_keyword(text, line, |sets, k| {
        super::keywords::shift_state(sets, k, forward)
    })?;
    changed_at(text, line, now, &changed)
}

/// Org `C-S-Right`/`C-S-Left` on a headline: the first keyword of the next
/// or previous keyword set, wrapping round; repeated and logged as
/// [`cycle_todo_at`] does (T1010, as Org 9.8.7). `None` off a headline.
#[must_use]
pub fn switch_todo_set_at(text: &str, line: usize, now: &str, forward: bool) -> Option<String> {
    let changed = super::keywords::change_keyword(text, line, |sets, k| {
        super::keywords::switch_set(sets, k, forward)
    })?;
    changed_at(text, line, now, &changed)
}

/// `changed` (headline `line` of `text` with its new keyword) repeated when
/// it is now done with a repeater, else logged as the file's markers ask.
fn changed_at(text: &str, line: usize, now: &str, changed: &str) -> Option<String> {
    let repeated = repeat_if_due(text, line, now, changed)?;
    if repeated == changed {
        return Some(super::logging::log_change(text, changed, line, now));
    }
    Some(repeated)
}

/// [`cycle_todo_at`]'s repeat: the repeated text, or the cycled text as it
/// is when the change does not repeat.
fn repeat_if_due(text: &str, line: usize, now: &str, cycled: &str) -> Option<String> {
    let cycled = cycled.to_string();
    let lines: Vec<&str> = cycled.split('\n').collect();
    let head = *lines.get(line)?;
    // Keywords come from the file's sets (T1010): any done state repeats,
    // a sequence goes back to its first state and a type set to the state
    // the task had, as Org 9.8.7 does.
    let sets = todo_sets(text);
    let was = text
        .split('\n')
        .nth(line)
        .and_then(|l| keyword_of(&sets, l))
        .unwrap_or_default();
    let Some(done) = keyword_of(&sets, head).filter(|k| is_done(&sets, k)) else {
        return Some(cycled);
    };
    let set = find(&sets, done).and_then(|(s, _)| sets.get(s))?;
    let back = if set.typed && !was.is_empty() {
        was
    } else {
        set.states.first()?.as_str()
    };
    let planning = next(line);
    let Some(plan_line) = lines
        .get(planning)
        .copied()
        .filter(|l| crate::properties_and_dates::is_planning(l))
    else {
        return Some(cycled);
    };
    let Some(repeating) = REPEATING.as_ref() else {
        return Some(cycled);
    };
    if !repeating.is_match(plan_line) {
        return Some(cycled);
    }
    let (y, m, d) = crate::properties_and_dates::parse_ymd(now.get(..10)?)?;
    let today = vix_civil_date::days_from_civil(y, m, d)?;
    let now_minutes = today
        .checked_mul(1440)?
        .checked_add(now.get(15..20).and_then(minutes_of).unwrap_or(0))?;
    let mut failed = false;
    let moved = repeating.replace_all(plan_line, |c: &regex::Captures<'_>| {
        let stamp = (|| {
            let (y, m, d) = crate::properties_and_dates::parse_ymd(c.get(1)?.as_str())?;
            let old = vix_civil_date::days_from_civil(y, m, d)?;
            let n: i64 = c.get(4)?.as_str().parse().ok()?;
            let (kind, unit) = (c.get(3)?.as_str(), c.get(5)?.as_str());
            let time = c.get(2).map_or("", |t| t.as_str());
            let (new, time) = if unit == "h" {
                repeat_hours(old, time, kind, n, now_minutes)?
            } else {
                (repeat_date(old, kind, n, unit, today)?, time.to_string())
            };
            let (ny, nm, nd) = vix_civil_date::civil_from_days(new)?;
            Some(format!(
                "<{ny:04}-{nm:02}-{nd:02} {}{} {}{}{}{}>",
                crate::properties_and_dates::weekday_name(new),
                time,
                c.get(3)?.as_str(),
                n,
                c.get(5)?.as_str(),
                c.get(6).map_or("", |w| w.as_str()),
            ))
        })();
        stamp.unwrap_or_else(|| {
            failed = true;
            c.get(0).map_or(String::new(), |s| s.as_str().to_string())
        })
    });
    if failed {
        return Some(cycled);
    }
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    *out.get_mut(planning)? = moved.into_owned();
    let stars = headline_level(head)?;
    let title = head.get(next(stars)..)?.strip_prefix(done)?.trim_start();
    let reset = format!("{}{back} {title}", head.get(..next(stars))?);
    *out.get_mut(line)? = crate::realign_tags(reset.trim_end());
    let repeated = crate::set_property(&out.join("\n"), line, "LAST_REPEAT", &format!("[{now}]"))?;
    let mut lines: Vec<String> = repeated.split('\n').map(str::to_string).collect();
    // The state line goes after the planning line and the property drawer.
    let mut at = next(planning);
    if owned_at(&lines, at).trim() == ":PROPERTIES:" {
        let end = lines.iter().skip(at).position(|l| l.trim() == ":END:");
        at = next(end.map_or(lines.len(), |p| at.saturating_add(p)));
    }
    // Org writes the note at the planning line's indentation (checked against
    // Org 9.8.7: column 0 under a flush planning line, three spaces under an
    // indented one).
    let indent: String = plan_line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let state = format!(
        "{indent}- State {:<12} from {:<12} [{now}]",
        format!("\"{done}\""),
        format!("\"{was}\"")
    );
    lines.insert(at.min(lines.len()), state);
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `+` moves an hour repeater once from its own time, `++` to the first
    /// step after now, `.+` from now; a time out of range is no time.
    #[test]
    fn hour_repeaters_move_as_their_kind_says() {
        let at = 10 * 60; // 10:00 on day 0
        let now = at + 150; // 12:30
        assert_eq!(
            repeat_hours(0, " 10:00", "+", 1, now),
            Some((0, " 11:00".to_string()))
        );
        assert_eq!(
            repeat_hours(0, " 10:00", "++", 1, now),
            Some((0, " 13:00".to_string()))
        );
        assert_eq!(
            repeat_hours(0, " 10:00", ".+", 1, now),
            Some((0, " 13:30".to_string()))
        );
        assert_eq!(minutes_of("23:59"), Some(1439));
        assert_eq!(minutes_of("24:00"), None);
        assert_eq!(minutes_of("10:60"), None);
    }

    /// One task through `cycle_todo_at` on 2026-12-14 at 09:00.
    fn repeat(text: &str) -> String {
        cycle_todo_at(text, 0, "2026-12-14 Mon 09:00").expect("a headline")
    }

    /// The planning line of a repeated task.
    fn planning_of(text: &str) -> String {
        repeat(text)
            .split('\n')
            .nth(1)
            .unwrap_or_default()
            .to_string()
    }

    /// T1011: `+1w` moves the date a week, the task goes back to `TODO`,
    /// `:LAST_REPEAT:` and a state line record the repeat, as Org does.
    #[test]
    fn a_weekly_task_done_moves_on_a_week_and_logs_it() {
        assert_eq!(
            repeat("* TODO Water\nSCHEDULED: <2026-12-10 Thu +1w>\nbody\n"),
            "* TODO Water\nSCHEDULED: <2026-12-17 Thu +1w>\n:PROPERTIES:\n\
             :LAST_REPEAT: [2026-12-14 Mon 09:00]\n:END:\n\
             - State \"DONE\"       from \"TODO\"       [2026-12-14 Mon 09:00]\nbody\n"
        );
    }

    /// T1011: the three repeater kinds: `+` once from the old date, `++`
    /// until after today, `.+` from today.
    #[test]
    fn the_three_repeaters_count_from_the_old_date_past_today_and_from_today() {
        let p = |stamp: &str| {
            planning_of(&format!("* TODO t\nSCHEDULED: {stamp}")).replace("SCHEDULED: ", "")
        };
        assert_eq!(p("<2026-12-01 Tue +1d>"), "<2026-12-02 Wed +1d>");
        assert_eq!(p("<2026-12-01 Tue ++1d>"), "<2026-12-15 Tue ++1d>");
        assert_eq!(p("<2026-12-01 Tue ++1w>"), "<2026-12-15 Tue ++1w>");
        assert_eq!(p("<2026-12-01 Tue .+2d>"), "<2026-12-16 Wed .+2d>");
        assert_eq!(p("<2026-11-14 Sat .+1m>"), "<2027-01-14 Thu .+1m>");
    }

    /// T1011: a month past a short month's end rolls over, as Emacs's date
    /// arithmetic does; a year from a leap day is the first of March.
    #[test]
    fn month_ends_and_leap_days_roll_over() {
        let p = |stamp: &str| {
            planning_of(&format!("* TODO t\nDEADLINE: {stamp}")).replace("DEADLINE: ", "")
        };
        assert_eq!(p("<2024-01-31 Wed +1m>"), "<2024-03-02 Sat +1m>");
        assert_eq!(p("<2025-01-31 Fri +1m>"), "<2025-03-03 Mon +1m>");
        assert_eq!(p("<2024-02-29 Thu +1y>"), "<2025-03-01 Sat +1y>");
        assert_eq!(p("<2026-12-20 Sun +1y>"), "<2027-12-20 Mon +1y>");
    }

    /// T1011: a time, a time range and a warning cookie are kept; both
    /// planning dates move.
    #[test]
    fn times_ranges_warnings_and_both_planning_dates_are_kept() {
        assert_eq!(
            planning_of(
                "* TODO t\nSCHEDULED: <2026-12-10 Thu 09:30 +1w> DEADLINE: <2026-12-11 Fri 10:00-11:00 +1w -2d>"
            ),
            "SCHEDULED: <2026-12-17 Thu 09:30 +1w> DEADLINE: <2026-12-18 Fri 10:00-11:00 +1w -2d>"
        );
    }

    /// T1011: an hour repeater moves the time (and the date past midnight):
    /// `+` once, `++` until after now (09:00), `.+` from now; a range keeps
    /// its length; without a time there is nothing to move, so the task is
    /// just done.
    #[test]
    fn hour_repeaters_move_the_time_and_the_date_past_midnight() {
        let p = |stamp: &str| {
            planning_of(&format!("* TODO t\nSCHEDULED: {stamp}")).replace("SCHEDULED: ", "")
        };
        assert_eq!(
            p("<2026-12-14 Mon 08:00 +2h>"),
            "<2026-12-14 Mon 10:00 +2h>"
        );
        assert_eq!(
            p("<2026-12-14 Mon 23:00 +2h>"),
            "<2026-12-15 Tue 01:00 +2h>"
        );
        assert_eq!(
            p("<2026-12-14 Mon 06:00 ++2h>"),
            "<2026-12-14 Mon 10:00 ++2h>"
        );
        assert_eq!(
            p("<2026-12-13 Sun 06:00 ++4h>"),
            "<2026-12-14 Mon 10:00 ++4h>"
        );
        assert_eq!(
            p("<2026-12-10 Thu 06:00 .+3h>"),
            "<2026-12-14 Mon 12:00 .+3h>"
        );
        assert_eq!(
            p("<2026-12-14 Mon 10:00-11:30 +1h>"),
            "<2026-12-14 Mon 11:00-12:30 +1h>"
        );
        assert_eq!(
            repeat("* TODO t\nSCHEDULED: <2026-12-14 Mon +2h>"),
            "* DONE t\nSCHEDULED: <2026-12-14 Mon +2h>"
        );
    }

    /// T1011: under an indented entry the layout is Org's, as Org 9.8.7 wrote
    /// it in Emacs 31.1 (batch, 2026-12-14 09:00 UTC): the property joins the
    /// drawer at its indentation, padded as `%-10s %s`, and the state line
    /// takes the planning line's indentation. Org also dropped the file's
    /// final newline; Vix keeps it.
    #[test]
    fn the_layout_under_an_indented_entry_is_orgs() {
        let emacs = "** TODO Deep\n   SCHEDULED: <2026-12-17 Thu +1w>\n   :PROPERTIES:\n   :ID: x\n   \
                     :LAST_REPEAT: [2026-12-14 Mon 09:00]\n   :END:\n   \
                     - State \"DONE\"       from \"TODO\"       [2026-12-14 Mon 09:00]";
        let vix = repeat(
            "** TODO Deep\n   SCHEDULED: <2026-12-10 Thu +1w>\n   :PROPERTIES:\n   :ID: x\n   :END:\n",
        );
        assert_eq!(vix, format!("{emacs}\n"));
        // A new drawer under an indented planning line (org-entry-put).
        assert_eq!(
            crate::set_property("** Deep\n   SCHEDULED: <2026-12-10 Thu>\n", 0, "NAME", "v"),
            Some("** Deep\n   SCHEDULED: <2026-12-10 Thu>\n   :PROPERTIES:\n   :NAME:     v\n   :END:\n".to_string())
        );
    }

    /// Without a repeater, or when the cycle does not reach `DONE`, the task
    /// cycles as before.
    #[test]
    fn a_task_without_a_repeater_is_just_done() {
        assert_eq!(
            repeat("* TODO t\nSCHEDULED: <2026-12-10 Thu>"),
            "* DONE t\nSCHEDULED: <2026-12-10 Thu>"
        );
        assert_eq!(
            repeat("* t\nSCHEDULED: <2026-12-10 Thu +1w>"),
            "* TODO t\nSCHEDULED: <2026-12-10 Thu +1w>"
        );
        assert_eq!(repeat("* TODO t"), "* DONE t");
        assert_eq!(
            cycle_todo_at("no headline", 0, "2026-12-14 Mon 09:00"),
            None
        );
    }
}
