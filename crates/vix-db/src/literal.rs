//! Values as SQL literals that the engine reads back unchanged (T1161,
//! T1162). Every builder of SQL that runs goes through [`text`] or
//! [`crate::catalog::quote_value`]. Owning spec:
//! `crates/vix-db/spec/index.md`, *Values in generated SQL*.

use std::fmt::Write as _;

use crate::connect::Kind;

/// `value` as a string literal that `kind` reads as exactly `value`, whatever
/// the server's settings, so no value can end its literal.
///
/// A `'` is doubled everywhere. A backslash is special on `MySQL` unless
/// `NO_BACKSLASH_ESCAPES` is set, and on `PostgreSQL` when
/// `standard_conforming_strings` is off, so a value holding one is written in a
/// form that does not depend on the setting: `E'…'` on `PostgreSQL`, the
/// `utf8mb4` bytes in hex on `MySQL`. A NUL, which would cut the statement
/// short, is written as hex (`MySQL`, `SQLite`) or as an escape the server
/// rejects (`PostgreSQL`, whose text cannot hold one).
pub(crate) fn text(kind: Kind, value: &str) -> String {
    let nul = value.contains('\0');
    let backslash = value.contains('\\');
    match kind {
        Kind::Sqlite if nul => format!("CAST(X'{}' AS TEXT)", hex(value)),
        Kind::Mysql if nul || backslash => format!("_utf8mb4 X'{}'", hex(value)),
        Kind::Postgres if nul || backslash => format!(
            "E'{}'",
            value
                .replace('\\', "\\\\")
                .replace('\'', "''")
                .replace('\0', "\\000")
        ),
        Kind::Sqlite | Kind::Postgres | Kind::Mysql => format!("'{}'", value.replace('\'', "''")),
    }
}

/// The bytes of `value` as lowercase hex digits.
fn hex(value: &str) -> String {
    value.bytes().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// Whether `value` is a number written the way `SQLite` prints it: digits with
/// an optional `-` and fraction, no `+` and no leading zero. So `7` and `1.5`,
/// but not `007`.
pub(crate) fn displayed_number(value: &str) -> bool {
    let body = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match body.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (body, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(whole) && (whole == "0" || !whole.starts_with('0')) && fraction.is_none_or(digits)
}

/// Whether a bare `value` means to `SQLite` what the quoted text would, in a
/// column of any declared type: the number it reads is printed back as
/// exactly `value`, so a `TEXT` column converts it to the same text.
pub(crate) fn exact_number(value: &str) -> bool {
    if !displayed_number(value) {
        return false;
    }
    if value.contains('.') {
        // At most the 15 significant digits `SQLite` prints, and not so small
        // that it switches to an exponent.
        value.parse::<f64>().is_ok_and(|f| {
            f.to_string() == value
                && f.abs() >= 0.0001
                && value.bytes().filter(u8::is_ascii_digit).count() <= 15
        })
    } else {
        value.parse::<i64>().is_ok_and(|n| n.to_string() == value)
    }
}

/// Whether a `SQLite` column of this declared type converts nothing, so a
/// value keeps the storage class it was written with: no type, a `BLOB`
/// affinity one, or `ANY`.
pub(crate) fn typeless(data_type: &str) -> bool {
    let t = data_type.to_ascii_uppercase();
    let affine = ["INT", "CHAR", "CLOB", "TEXT"]
        .iter()
        .any(|word| t.contains(word));
    t.is_empty() || t == "ANY" || (!affine && t.contains("BLOB"))
}

/// The `SQLite` condition finding the cell that shows `value` in the column
/// `col` (already quoted) when the column's type does not say whether that is
/// a number or text: the text, or a number stored as a number. Both may match,
/// which an edit refuses (it must affect one row).
pub(crate) fn number_or_text(col: &str, value: &str) -> String {
    let literal = text(Kind::Sqlite, value);
    if displayed_number(value) {
        format!("({col} = {literal} OR (typeof({col}) IN ('integer', 'real') AND {col} = {value}))")
    } else {
        format!("{col} = {literal}")
    }
}

/// The `SQLite` value that gives the typeless column `col` (already quoted)
/// the typed `value` without changing what kind of value it holds: text stays
/// text, and anything else takes a number as a number.
pub(crate) fn keeping_type(col: &str, value: &str) -> String {
    let literal = text(Kind::Sqlite, value);
    if displayed_number(value) {
        format!("CASE WHEN typeof({col}) = 'text' THEN {literal} ELSE {value} END")
    } else {
        literal
    }
}

/// `text` with its line breaks blanked, for a `--` comment: a name holding a
/// newline would otherwise put its next line into the script as SQL.
pub(crate) fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}
