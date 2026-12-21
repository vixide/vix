//! Sorting, filtering and finding, shared by every grid (T1030): one
//! comparison, one sort rule, one filter match and one find.

use std::borrow::Cow;
use std::cmp::Ordering;

use crate::{SortMark, add_or, sub_or};

/// The comparison every grid sorts by, ascending: numbers first, compared as
/// numbers; then text, compared without regard to case (and then exactly,
/// so the order is total); then empty cells. A cell that parses as a finite
/// number after trimming is a number; one of only spaces is empty.
#[must_use]
pub fn compare_cells(a: &str, b: &str) -> Ordering {
    match (class(a), class(b)) {
        (Class::Number(x), Class::Number(y)) => x.total_cmp(&y),
        (Class::Text, Class::Text) => {
            let (la, lb) = (a.to_lowercase(), b.to_lowercase());
            la.cmp(&lb).then_with(|| a.cmp(b))
        }
        (ca, cb) => ca.rank().cmp(&cb.rank()),
    }
}

/// What a cell sorts as.
#[derive(Debug, Clone, Copy)]
enum Class {
    /// A finite number.
    Number(f64),
    /// Anything else that is not blank.
    Text,
    /// Blank.
    Empty,
}

impl Class {
    /// Numbers, then text, then empty.
    fn rank(self) -> u8 {
        match self {
            Class::Number(_) => 0,
            Class::Text => 1,
            Class::Empty => 2,
        }
    }
}

/// The class of `cell`.
fn class(cell: &str) -> Class {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return Class::Empty;
    }
    match trimmed.parse::<f64>() {
        Ok(n) if n.is_finite() => Class::Number(n),
        _ => Class::Text,
    }
}

/// The sort rule every grid follows: `s` on a column sorts it ascending,
/// again descending, again off; `s` on another column starts ascending
/// there.
#[must_use]
pub fn cycle_sort(sort: Option<SortMark>, col: usize) -> Option<SortMark> {
    match sort {
        Some(SortMark {
            col: c,
            ascending: true,
        }) if c == col => Some(SortMark {
            col,
            ascending: false,
        }),
        Some(SortMark {
            col: c,
            ascending: false,
        }) if c == col => None,
        _ => Some(SortMark {
            col,
            ascending: true,
        }),
    }
}

/// Sort `rows` (row indices) by `sort`'s column, reading each cell with
/// `cell(row, col)`. Stable, so equal cells keep their order; descending
/// reverses numbers and text but empty cells stay last either way.
pub fn sort_rows<'a>(
    rows: &mut [usize],
    sort: SortMark,
    cell: impl Fn(usize, usize) -> Cow<'a, str>,
) {
    // Each key is read once, not once per comparison.
    let mut keyed: Vec<(usize, Cow<'a, str>)> =
        rows.iter().map(|&r| (r, cell(r, sort.col))).collect();
    keyed.sort_by(|(_, a), (_, b)| {
        let (ea, eb) = (a.trim().is_empty(), b.trim().is_empty());
        if ea || eb {
            return ea.cmp(&eb);
        }
        let ord = compare_cells(a, b);
        if sort.ascending { ord } else { ord.reverse() }
    });
    for (slot, (r, _)) in rows.iter_mut().zip(keyed) {
        *slot = r;
    }
}

/// The rule a plain header click follows (T1034): `cycle_sort` on `col`
/// when it is the only key, otherwise `col` alone, ascending. Used by `s`
/// as well, so one key and one click do the same.
#[must_use]
pub fn cycle_sort_keys(keys: &[SortMark], col: usize) -> Vec<SortMark> {
    let only = match keys {
        [one] => Some(*one),
        _ => None,
    };
    cycle_sort(only, col).into_iter().collect()
}

/// The rule a Shift+click on a header (or `S`) follows (T1034): a column
/// not yet sorted is added as the next key, ascending; a key already there
/// turns descending, then is removed. The other keys keep their places.
#[must_use]
pub fn add_sort_key(keys: &[SortMark], col: usize) -> Vec<SortMark> {
    let mut out: Vec<SortMark> = keys.to_vec();
    match out.iter().position(|k| k.col == col) {
        Some(at) => {
            if out.get(at).is_some_and(|k| k.ascending) {
                if let Some(k) = out.get_mut(at) {
                    k.ascending = false;
                }
            } else {
                out.remove(at);
            }
        }
        None => out.push(SortMark {
            col,
            ascending: true,
        }),
    }
    out
}

/// Sort `rows` by several keys, the first deciding first (T1034); each key
/// compares as [`sort_rows`] does, empty cells last in either direction.
/// Stable; with no keys the order is left alone.
pub fn sort_rows_by<'a>(
    rows: &mut [usize],
    keys: &[SortMark],
    cell: impl Fn(usize, usize) -> Cow<'a, str>,
) {
    if keys.is_empty() {
        return;
    }
    // Each key cell is read once, not once per comparison.
    let mut keyed: Vec<(usize, Vec<Cow<'a, str>>)> = rows
        .iter()
        .map(|&r| (r, keys.iter().map(|k| cell(r, k.col)).collect()))
        .collect();
    keyed.sort_by(|(_, a), (_, b)| {
        for (k, (x, y)) in keys.iter().zip(a.iter().zip(b.iter())) {
            let ord = key_order(x, y, k.ascending);
            if ord != Ordering::Equal {
                return ord;
            }
        }
        Ordering::Equal
    });
    for (slot, (r, _)) in rows.iter_mut().zip(keyed) {
        *slot = r;
    }
}

/// One key's order of two cells: empty last, otherwise `compare_cells`,
/// reversed when descending.
fn key_order(a: &str, b: &str, ascending: bool) -> Ordering {
    let (ea, eb) = (a.trim().is_empty(), b.trim().is_empty());
    if ea || eb {
        return ea.cmp(&eb);
    }
    let ord = compare_cells(a, b);
    if ascending { ord } else { ord.reverse() }
}

/// [`visible_rows`] with several sort keys (T1034).
#[must_use]
pub fn visible_rows_by<'a>(
    count: usize,
    cols: usize,
    filter: &str,
    keys: &[SortMark],
    cell: impl Fn(usize, usize) -> Cow<'a, str>,
) -> Vec<usize> {
    let needle = filter.to_lowercase();
    let mut out: Vec<usize> = (0..count)
        .filter(|&r| row_matches((0..cols).map(|c| cell(r, c)), &needle))
        .collect();
    sort_rows_by(&mut out, keys, cell);
    out
}

/// Whether some cell of a row contains `needle`, which is already lower
/// case; an empty needle matches every row.
#[must_use]
pub fn row_matches<'a>(mut cells: impl Iterator<Item = Cow<'a, str>>, needle: &str) -> bool {
    needle.is_empty() || cells.any(|c| c.to_lowercase().contains(needle))
}

/// The rows a grid shows, in order: of the `count` rows (of `cols`
/// columns, read with `cell(row, col)`), those with a cell containing
/// `filter` (case-insensitive; all when it is empty), sorted by `sort`.
#[must_use]
pub fn visible_rows<'a>(
    count: usize,
    cols: usize,
    filter: &str,
    sort: Option<SortMark>,
    cell: impl Fn(usize, usize) -> Cow<'a, str>,
) -> Vec<usize> {
    let needle = filter.to_lowercase();
    let mut out: Vec<usize> = (0..count)
        .filter(|&r| row_matches((0..cols).map(|c| cell(r, c)), &needle))
        .collect();
    if let Some(sort) = sort {
        sort_rows(&mut out, sort, cell);
    }
    out
}

/// The next (or previous) cell containing `query` (case-insensitive) in a
/// grid of `rows` shown rows by `cols` columns, reading row-major from just
/// after (or before) `from` and wrapping around; `None` when no cell has
/// it or the query is empty.
#[must_use]
pub fn find<'a>(
    (rows, cols): (usize, usize),
    from: (usize, usize),
    forward: bool,
    query: &str,
    cell: impl Fn(usize, usize) -> Cow<'a, str>,
) -> Option<(usize, usize)> {
    let needle = query.to_lowercase();
    if needle.is_empty() {
        return None;
    }
    let total = rows.checked_mul(cols).filter(|t| *t > 0)?;
    let start = from.0.checked_mul(cols)?.checked_add(from.1)?;
    for step in 1..=total {
        let idx = if forward {
            start.checked_add(step)?.checked_rem(total)?
        } else {
            add_or(start, total, usize::MAX)
                .checked_sub(step)?
                .checked_rem(total)?
        };
        let (r, c) = (idx.checked_div(cols)?, idx.checked_rem(cols)?);
        if cell(r, c).to_lowercase().contains(&needle) {
            return Some((r, c));
        }
    }
    None
}

/// Rows of cells as tab-separated text, one line per row, with no newline
/// after the last (what the grids copy).
#[must_use]
pub fn tsv<'a>(rows: impl IntoIterator<Item = Vec<Cow<'a, str>>>) -> String {
    rows.into_iter()
        .map(|cells| cells.join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The shown position of the row whose index is `row`, if it is shown.
#[must_use]
pub fn position_of(order: &[usize], row: usize) -> Option<usize> {
    order.iter().position(|&r| r == row)
}

/// The last index of `len` items (0 for none).
#[must_use]
pub fn last_index(len: usize) -> usize {
    sub_or(len, 1, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[&str]) -> Vec<String> {
        rows.iter().map(ToString::to_string).collect()
    }

    fn sorted(cells: &[String], ascending: bool) -> Vec<String> {
        let mut rows: Vec<usize> = (0..cells.len()).collect();
        sort_rows(&mut rows, SortMark { col: 0, ascending }, |r, _| {
            Cow::Borrowed(cells[r].as_str())
        });
        rows.into_iter().map(|r| cells[r].clone()).collect()
    }

    #[test]
    fn numbers_as_numbers_then_text_then_empty() {
        let cells = table(&["b", "", "10", "A", "9", " ", "-1.5", "nan"]);
        assert_eq!(
            sorted(&cells, true),
            table(&["-1.5", "9", "10", "A", "b", "nan", "", " "])
        );
        assert_eq!(
            sorted(&cells, false),
            table(&["nan", "b", "A", "10", "9", "-1.5", "", " "]),
            "descending reverses numbers and text; empty cells stay last"
        );
    }

    #[test]
    fn the_sort_cycles_ascending_descending_off_and_restarts_on_another_column() {
        let asc = cycle_sort(None, 2);
        assert_eq!(
            asc,
            Some(SortMark {
                col: 2,
                ascending: true
            })
        );
        let desc = cycle_sort(asc, 2);
        assert_eq!(
            desc,
            Some(SortMark {
                col: 2,
                ascending: false
            })
        );
        assert_eq!(cycle_sort(desc, 2), None);
        assert_eq!(
            cycle_sort(desc, 1),
            Some(SortMark {
                col: 1,
                ascending: true
            })
        );
    }

    #[test]
    fn the_filter_keeps_matching_rows_in_sorted_order() {
        let rows = [["Ada", "3"], ["Grace", "1"], ["Radia", "2"]];
        let read = |r: usize, c: usize| Cow::Borrowed(rows[r][c]);
        assert_eq!(visible_rows(3, 2, "", None, read), vec![0, 1, 2]);
        assert_eq!(visible_rows(3, 2, "AD", None, read), vec![0, 2]);
        let by_number = Some(SortMark {
            col: 1,
            ascending: true,
        });
        assert_eq!(visible_rows(3, 2, "", by_number, read), vec![1, 2, 0]);
        assert_eq!(visible_rows(3, 2, "a", by_number, read), vec![1, 2, 0]);
    }

    #[test]
    fn find_wraps_both_ways() {
        let rows = [["x", "hit"], ["no", "no"], ["HIT", "y"]];
        let read = |r: usize, c: usize| Cow::Borrowed(rows[r][c]);
        assert_eq!(find((3, 2), (0, 0), true, "hit", read), Some((0, 1)));
        assert_eq!(find((3, 2), (0, 1), true, "hit", read), Some((2, 0)));
        assert_eq!(
            find((3, 2), (2, 0), true, "hit", read),
            Some((0, 1)),
            "wraps"
        );
        assert_eq!(
            find((3, 2), (0, 1), false, "hit", read),
            Some((2, 0)),
            "wraps back"
        );
        assert_eq!(find((3, 2), (2, 0), false, "hit", read), Some((0, 1)));
        assert_eq!(find((3, 2), (0, 0), true, "zzz", read), None);
        assert_eq!(find((3, 2), (0, 0), true, "", read), None);
        assert_eq!(find((0, 2), (0, 0), true, "hit", read), None);
    }

    #[test]
    fn rows_copy_as_tab_separated_lines() {
        let rows = vec![
            vec![Cow::Borrowed("a"), Cow::Borrowed("b")],
            vec![Cow::Borrowed("1"), Cow::Borrowed("")],
        ];
        assert_eq!(tsv(rows), "a\tb\n1\t");
        assert_eq!(tsv(Vec::<Vec<Cow<'_, str>>>::new()), "");
    }

    #[test]
    fn several_keys_sort_in_order_and_shift_adds_cycles_and_removes() {
        let rows = [["b", "2"], ["a", "2"], ["c", "1"], ["a", "1"]];
        let read = |r: usize, c: usize| Cow::Borrowed(rows[r][c]);
        let asc = |col| SortMark {
            col,
            ascending: true,
        };
        let keys = add_sort_key(&[asc(1)], 0);
        assert_eq!(keys, vec![asc(1), asc(0)]);
        assert_eq!(visible_rows_by(4, 2, "", &keys, read), vec![3, 2, 1, 0]);
        let keys = add_sort_key(&keys, 0);
        assert!(!keys[1].ascending, "again turns the second key descending");
        assert_eq!(visible_rows_by(4, 2, "", &keys, read), vec![2, 3, 0, 1]);
        assert_eq!(add_sort_key(&keys, 0), vec![asc(1)], "then removes it");
        assert_eq!(visible_rows_by(4, 2, "", &[], read), vec![0, 1, 2, 3]);
        // A plain click: one key cycles, several restart on the clicked one.
        assert_eq!(cycle_sort_keys(&[asc(1), asc(0)], 0), vec![asc(0)]);
        assert_eq!(cycle_sort_keys(&[asc(0)], 0).len(), 1);
        assert!(!cycle_sort_keys(&[asc(0)], 0)[0].ascending);
        assert_eq!(
            cycle_sort_keys(
                &[SortMark {
                    col: 0,
                    ascending: false
                }],
                0
            ),
            Vec::<SortMark>::new()
        );
    }

    #[test]
    fn positions_and_last_index() {
        assert_eq!(position_of(&[4, 2, 7], 7), Some(2));
        assert_eq!(position_of(&[4, 2, 7], 3), None);
        assert_eq!(last_index(0), 0);
        assert_eq!(last_index(3), 2);
    }

    #[test]
    fn sorting_another_column_starts_it_ascending_whatever_this_one_was() {
        for ascending in [true, false] {
            assert_eq!(
                cycle_sort(Some(SortMark { col: 1, ascending }), 0),
                Some(SortMark {
                    col: 0,
                    ascending: true
                }),
                "from column 1 ascending={ascending}"
            );
        }
    }

    #[test]
    fn an_empty_cell_sorts_last_both_ways() {
        use std::cmp::Ordering;
        for ascending in [true, false] {
            assert_eq!(key_order("", "b", ascending), Ordering::Greater);
            assert_eq!(key_order("b", "  ", ascending), Ordering::Less);
            assert_eq!(key_order(" ", "", ascending), Ordering::Equal);
        }
        assert_eq!(
            key_order("a", "b", false),
            Ordering::Greater,
            "descending reverses the rest"
        );
    }

    // Equivalent mutant: `find`'s `filter(|t| *t > 0)` as `>= 0` lets an
    // empty grid through, but its loop over `1..=0` never runs: still `None`.
}
