//! How Org lays out a column when it aligns a table (T1009, checked against
//! Org 9.8.7 with Emacs golden cases): display widths, Org's number rule,
//! the `<l>` / `<r>` / `<c>` alignment cookies, and the table's indentation.

use crate::{Row, Table};
use unicode_width::UnicodeWidthStr;

/// The widest a `#+TBLFM:` formula may grow a row: a target column past it
/// is dropped like column zero. Without it `$1092894793=1` asked for a
/// billion cells (`cargo fuzz run org_table` ran out of memory on it).
pub(crate) const MAX_FORMULA_COLUMNS: usize = 1024;

/// The 0-based field a formula's 1-based target column `col` writes, or
/// `None` for column zero and columns past [`MAX_FORMULA_COLUMNS`].
pub(crate) fn formula_column(col: usize) -> Option<usize> {
    col.checked_sub(1).filter(|&c| c < MAX_FORMULA_COLUMNS)
}

/// How a column's cells sit in their padded width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    /// Flush left (text).
    Left,
    /// Flush right (numbers).
    Right,
    /// Centred, the odd space going right (a `<c>` cookie).
    Center,
}

/// The display width of `cell`, as Emacs counts columns (a CJK character
/// is two).
pub(crate) fn width(cell: &str) -> usize {
    cell.width()
}

/// Whether `cell` is a number by Org's `org-table-number-regexp`: digits with
/// signs, dots, exponents, `%`, `:` and the like around them (`-1`,
/// `2.5e3`, `10%`, `4x`), a `0x` hex number, a `16#ff` radix number,
/// `nan` or `inf`, each optionally after `<` or `>`.
pub(crate) fn is_org_number(cell: &str) -> bool {
    let s = cell.strip_prefix(['<', '>']).unwrap_or(cell);
    if matches!(s, "nan" | "inf" | "-inf" | "+inf" | "uinf") {
        return true;
    }
    let unsigned = s.strip_prefix(['-', '+']).unwrap_or(s);
    if let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        return !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit() || c == '.');
    }
    if let Some((radix, digits)) = unsigned.split_once('#') {
        return !radix.is_empty()
            && radix.chars().all(|c| c.is_ascii_digit())
            && !digits.is_empty()
            && digits
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.');
    }
    let Some(first_digit) = s.find(|c: char| c.is_ascii_digit()) else {
        return false;
    };
    let (before, after) = s.split_at(first_digit);
    before.chars().all(|c| "-+^.".contains(c))
        && after
            .chars()
            .all(|c| c.is_ascii_digit() || "-+^.eEdDx()%:".contains(c))
}

/// The alignment a cookie cell (`<l>`, `<r>`, `<c>`, optionally with a width
/// such as `<l10>`) asks for, or `None` when `cell` is not one (a bare width
/// cookie, `<10>`, asks for none).
fn cookie(cell: &str) -> Option<Align> {
    let inner = cell.strip_prefix('<')?.strip_suffix('>')?;
    let mut chars = inner.chars();
    let align = match chars.next()? {
        'l' => Align::Left,
        'r' => Align::Right,
        'c' => Align::Center,
        _ => return None,
    };
    chars.all(|c| c.is_ascii_digit()).then_some(align)
}

/// Each column's alignment, as Org decides it: the column's alignment cookie
/// when it has one, else right when at least half its non-empty cells are
/// numbers (`org-table-number-fraction`, 0.5), else left.
pub(crate) fn column_alignment(table: &Table, ncols: usize) -> Vec<Align> {
    (0..ncols)
        .map(|c| {
            let cells: Vec<&str> = table
                .rows
                .iter()
                .filter_map(|r| match r {
                    Row::Data(cells) => cells.get(c).map(String::as_str),
                    Row::Hline => None,
                })
                .collect();
            if let Some(a) = cells.iter().find_map(|c| cookie(c)) {
                return a;
            }
            let filled = cells.iter().filter(|c| !c.is_empty()).count();
            let numbers = cells.iter().filter(|c| is_org_number(c)).count();
            // At least half the filled cells are numbers (and one is filled).
            if numbers * 2 >= filled.max(1) {
                Align::Right
            } else {
                Align::Left
            }
        })
        .collect()
}

/// `cell` padded to `w` display columns as `align` places it.
pub(crate) fn pad(cell: &str, w: usize, align: Align) -> String {
    let gap = w.saturating_sub(width(cell));
    let (left, right) = match align {
        Align::Left => (0, gap),
        Align::Right => (gap, 0),
        Align::Center => (gap / 2, gap - gap / 2),
    };
    format!("{}{cell}{}", " ".repeat(left), " ".repeat(right))
}

/// [`crate::render`] of `table`, each line indented as line `first` of
/// `text` (the table's first line) is, as Org keeps a table's indentation.
pub(crate) fn render_at(text: &str, first: usize, table: &Table) -> String {
    let line = text.split('\n').nth(first).unwrap_or_default();
    let indent = line
        .get(..line.len() - line.trim_start().len())
        .unwrap_or_default();
    let rendered = crate::render(table);
    if indent.is_empty() {
        return rendered;
    }
    rendered
        .split('\n')
        .map(|l| format!("{indent}{l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A formula's target column is 1-based and capped at the limit; hex and
    /// radix numbers take only their own digits (and `.`).
    #[test]
    fn formula_columns_and_number_edges() {
        assert_eq!(formula_column(0), None);
        assert_eq!(formula_column(1), Some(0));
        assert_eq!(
            formula_column(MAX_FORMULA_COLUMNS),
            Some(MAX_FORMULA_COLUMNS - 1)
        );
        assert_eq!(formula_column(MAX_FORMULA_COLUMNS + 1), None);
        assert!(is_org_number("0x1.8") && is_org_number("2#1.1"));
        for n in ["0x", "0xZZ", "2#", "#101", "a#1", "2#1!"] {
            assert!(!is_org_number(n), "{n} is not a number");
        }
    }

    #[test]
    fn org_numbers() {
        for n in [
            "1", "-1", "2.5e3", "10%", "4x", "<3", "0xff", "16#ff", "nan", "-inf", "1:30",
        ] {
            assert!(is_org_number(n), "{n}");
        }
        for t in ["", "ab", "x1", "e5", "0x", "#1", "1#", "1 2"] {
            assert!(!is_org_number(t), "{t}");
        }
    }

    #[test]
    fn cookies_and_padding() {
        assert_eq!(cookie("<c>"), Some(Align::Center));
        assert_eq!(cookie("<l10>"), Some(Align::Left));
        assert_eq!(cookie("<10>"), None);
        assert_eq!(cookie("<lx>"), None);
        assert_eq!(cookie("<>"), None);
        assert_eq!(cookie("<x>"), None);
        assert_eq!(pad("a", 4, Align::Center), " a  ");
        assert_eq!(pad("日本", 6, Align::Right), "  日本");
    }
}
