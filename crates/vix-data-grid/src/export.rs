//! The text the grids' context menu copies and exports rows as (T1033):
//! tab-separated ([`crate::tsv`]), CSV and JSON. SQL `INSERT`s need the
//! database's quoting and are written by the results grid (`vix-db`).

use std::fmt::Write as _;

/// One CSV field, quoted (RFC 4180) when it holds a comma, a quote, a line
/// break or leading or trailing space; inner quotes doubled.
fn csv_field(text: &str) -> String {
    let needs =
        text.contains([',', '"', '\n', '\r']) || text.starts_with(' ') || text.ends_with(' ');
    if needs {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// The header line and then each row as CSV (RFC 4180 quoting), lines
/// ending in `\n`.
#[must_use]
pub fn csv(header: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for line in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        let fields: Vec<String> = line.iter().map(|c| csv_field(c)).collect();
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

/// The header line and then each row as TSV, lines ending in `\n` (what
/// Export Selected Rows writes to a `.tsv` file, T1052). TSV has no
/// quoting, so a tab or line break inside a cell is written as one space
/// and every line keeps its columns.
#[must_use]
pub fn tsv_file(header: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for line in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        let fields: Vec<String> = line
            .iter()
            .map(|c| c.replace("\r\n", " ").replace(['\t', '\n', '\r'], " "))
            .collect();
        out.push_str(&fields.join("\t"));
        out.push('\n');
    }
    out
}

/// `text` as a JSON string literal.
fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The rows as a JSON array of objects keyed by the header, every value a
/// string (a grid cell is text); one object per line.
#[must_use]
pub fn json(header: &[String], rows: &[Vec<String>]) -> String {
    let objects: Vec<String> = rows
        .iter()
        .map(|row| {
            let pairs: Vec<String> = header
                .iter()
                .enumerate()
                .map(|(c, name)| {
                    let value = row.get(c).map_or("", String::as_str);
                    format!("{}: {}", json_string(name), json_string(value))
                })
                .collect();
            format!("  {{{}}}", pairs.join(", "))
        })
        .collect();
    if objects.is_empty() {
        "[]\n".to_string()
    } else {
        format!("[\n{}\n]\n", objects.join(",\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(cells: &[&str]) -> Vec<String> {
        cells.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn csv_quotes_only_what_needs_it() {
        let header = strings(&["name", "note"]);
        let rows = vec![strings(&["Ada", "a, b"]), strings(&["O\"Hara", " x"])];
        assert_eq!(
            csv(&header, &rows),
            "name,note\nAda,\"a, b\"\n\"O\"\"Hara\",\" x\"\n"
        );
    }

    #[test]
    fn tsv_files_keep_their_columns_and_take_no_quotes() {
        let header = strings(&["name", "note"]);
        let rows = vec![
            strings(&["Ada", "a\tb"]),
            strings(&["O\"Hara", "two\r\nlines\n"]),
        ];
        assert_eq!(
            tsv_file(&header, &rows),
            "name\tnote\nAda\ta b\nO\"Hara\ttwo lines \n"
        );
    }

    #[test]
    fn json_escapes_and_keys_by_header() {
        let header = strings(&["k", "v"]);
        let rows = vec![strings(&["a\"b", "line\nbreak\u{1}"]), strings(&["c"])];
        assert_eq!(
            json(&header, &rows),
            "[\n  {\"k\": \"a\\\"b\", \"v\": \"line\\nbreak\\u0001\"},\n  {\"k\": \"c\", \"v\": \"\"}\n]\n"
        );
        assert_eq!(json(&header, &[]), "[]\n");
    }

    #[test]
    fn a_space_stays_and_a_control_character_is_escaped_in_json() {
        assert_eq!(json_string(" a b "), "\" a b \"");
        let escaped = |hex: &str| format!("\"\\{}{hex}\"", 'u');
        assert_eq!(json_string("\u{1f}"), escaped("001f"));
        assert_eq!(json_string("\u{0}"), escaped("0000"));
    }
}
