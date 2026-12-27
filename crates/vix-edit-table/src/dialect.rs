//! The delimited file's own shape, kept so a save gives it back (T1120): the
//! delimiter, the byte order mark, each row's line break, the final newline
//! and the quoting. A field that was not edited is written as it was read,
//! so an unchanged grid is the input, byte for byte.

/// The delimiters looked for, the likeliest first.
const DELIMITERS: [char; 4] = [',', ';', '\t', '|'];

/// The rows read to tell the delimiter.
const SAMPLE_ROWS: usize = 32;

/// Which fields a file quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quoting {
    /// None: a `"` is text (TSV).
    Off,
    /// Those that must be, and those that were.
    AsRead,
    /// Every one, so a new one is too.
    All,
}

/// How a file writes its fields.
#[derive(Debug, Clone)]
pub(crate) struct Dialect {
    /// What separates two fields.
    delimiter: char,
    /// Which fields are quoted.
    quoting: Quoting,
    /// Whether the text began with a byte order mark.
    bom: bool,
    /// The break a row without one of its own gets.
    newline: &'static str,
    /// Whether the last row ends with a break.
    final_newline: bool,
}

/// One field as read.
#[derive(Debug, Clone)]
struct Field {
    /// The cell's text.
    value: String,
    /// The characters the file had for it, quotes included.
    raw: String,
}

/// One row as read.
#[derive(Debug, Clone)]
pub(crate) struct RowForm {
    /// Its fields, in the file's column order.
    fields: Vec<Field>,
    /// Its line break; empty on a last row without one.
    end: &'static str,
}

impl RowForm {
    /// The cells' texts.
    pub(crate) fn values(&self) -> Vec<String> {
        self.fields.iter().map(|f| f.value.clone()).collect()
    }
}

/// A row to write: its cells, and how it was read unless it is new.
pub(crate) struct Row<'a> {
    /// The cells, in the grid's column order.
    pub(crate) cells: &'a [String],
    /// The row as read.
    pub(crate) form: Option<&'a RowForm>,
}

/// Which file column each grid column is, so a field keeps its spelling when
/// columns are inserted or deleted beside it.
pub(crate) struct Columns<'a> {
    /// Per grid column, its id: below `width`, the column it was in the file.
    pub(crate) ids: &'a [u64],
    /// How many columns the file had.
    pub(crate) width: u64,
}

/// Read delimited `text`: tab-separated without quoting when `tsv`, else with
/// the delimiter its first rows use and RFC 4180 quoting.
pub(crate) fn read(text: &str, tsv: bool) -> (Dialect, Vec<RowForm>) {
    let (bom, body) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    // A file with no `\n` at all ends its rows with a lone `\r`.
    let cr_ends = !body.contains('\n');
    let delimiter = if tsv { '\t' } else { sniff(body, cr_ends) };
    let rows = split(body, delimiter, !tsv, cr_ends, usize::MAX);
    let newline = rows
        .iter()
        .map(|r| r.end)
        .find(|e| !e.is_empty())
        .unwrap_or("\n");
    let final_newline = rows.last().is_some_and(|r| !r.end.is_empty());
    let all_quoted = !rows.is_empty()
        && rows
            .iter()
            .all(|r| r.fields.iter().all(|f| f.raw.starts_with('"')));
    let quoting = match (tsv, all_quoted) {
        (true, _) => Quoting::Off,
        (false, false) => Quoting::AsRead,
        (false, true) => Quoting::All,
    };
    let dialect = Dialect {
        delimiter,
        quoting,
        bom,
        newline,
        final_newline,
    };
    (dialect, rows)
}

/// The delimiter of `body`: the one in the first row that the most of the
/// sampled rows use as often, then the more often there; a comma when the
/// first row has none.
fn sniff(body: &str, cr_ends: bool) -> char {
    let mut best = (',', (0, 0));
    for delimiter in DELIMITERS {
        let rows = split(body, delimiter, true, cr_ends, SAMPLE_ROWS);
        let mut counts = rows
            .iter()
            .filter(|r| r.fields.iter().any(|f| !f.raw.is_empty()) || r.fields.len() > 1)
            .map(|r| r.fields.len());
        let Some(first) = counts.next().filter(|&n| n > 1) else {
            continue;
        };
        let agreeing = counts.filter(|&n| n == first).count();
        if (agreeing, first) > best.1 || best.1 == (0, 0) {
            best = (delimiter, (agreeing, first));
        }
    }
    best.0
}

/// Split `body` into at most `limit` rows of fields, losing nothing: every
/// character is in a field's raw text, a delimiter or a row's end.
fn split(body: &str, delimiter: char, quoting: bool, cr_ends: bool, limit: usize) -> Vec<RowForm> {
    let mut rows = Vec::new();
    let mut fields = Vec::new();
    let mut value = String::new();
    let mut raw = String::new();
    let mut quoted = false;
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if quoting && c == '"' {
            raw.push(c);
            if quoted && chars.next_if_eq(&'"').is_some() {
                raw.push('"');
                value.push('"');
            } else {
                quoted = !quoted;
            }
            continue;
        }
        let end = match c {
            _ if quoted => None,
            '\n' => Some("\n"),
            '\r' if chars.next_if_eq(&'\n').is_some() => Some("\r\n"),
            '\r' if cr_ends => Some("\r"),
            _ => None,
        };
        if !quoted && (end.is_some() || c == delimiter) {
            fields.push(Field {
                value: std::mem::take(&mut value),
                raw: std::mem::take(&mut raw),
            });
            if let Some(end) = end {
                rows.push(RowForm {
                    fields: std::mem::take(&mut fields),
                    end,
                });
                if rows.len() >= limit {
                    return rows;
                }
            }
            continue;
        }
        value.push(c);
        raw.push(c);
    }
    if !raw.is_empty() || !fields.is_empty() {
        fields.push(Field { value, raw });
        rows.push(RowForm { fields, end: "" });
    }
    rows
}

impl Dialect {
    /// The text of `rows`, in the order given.
    pub(crate) fn write(&self, rows: &[Row<'_>], columns: &Columns<'_>) -> String {
        let mut out = String::new();
        if self.bom {
            out.push('\u{feff}');
        }
        let count = rows.len();
        for (i, row) in rows.iter().enumerate() {
            let line = self.line(row, columns);
            let last = i.checked_add(1) == Some(count);
            // An empty last row with no break after it would be no row.
            let quotes = self.quoting != Quoting::Off;
            if line.is_empty() && last && !self.final_newline && count > 1 && quotes {
                out.push_str("\"\"");
            } else {
                out.push_str(&line);
            }
            if !last || self.final_newline {
                let own = row.form.map_or("", |f| f.end);
                out.push_str(if own.is_empty() { self.newline } else { own });
            }
        }
        out
    }

    /// One row's fields, without its break.
    fn line(&self, row: &Row<'_>, columns: &Columns<'_>) -> String {
        let read: Vec<Option<&Field>> = columns
            .ids
            .iter()
            .map(|&id| {
                let at = usize::try_from(id).ok()?;
                row.form?.fields.get(at)
            })
            .collect();
        // A short row stays short: the padding the grid added is not written
        // unless something was typed in it, or a column was inserted.
        let present = row
            .cells
            .iter()
            .zip(columns.ids)
            .zip(&read)
            .rposition(|((cell, &id), field)| {
                row.form.is_none() || id >= columns.width || field.is_some() || !cell.is_empty()
            })
            .and_then(|last| last.checked_add(1))
            .unwrap_or(0);
        let mut line = String::new();
        for (i, (cell, field)) in row.cells.iter().zip(&read).take(present).enumerate() {
            if i > 0 {
                line.push(self.delimiter);
            }
            match field {
                Some(f) if f.value == *cell => line.push_str(&f.raw),
                _ => self.push_field(
                    &mut line,
                    cell,
                    field.is_some_and(|f| f.raw.starts_with('"')),
                ),
            }
        }
        line
    }

    /// Append an edited or new cell, quoted when it must be, when it was, or
    /// when the file quotes everything. No formula guard: the file gets what
    /// was typed.
    fn push_field(&self, line: &mut String, cell: &str, was_quoted: bool) {
        let needed = cell.contains([self.delimiter, '"', '\n', '\r']);
        let quote = match self.quoting {
            Quoting::Off => false,
            Quoting::AsRead => needed || was_quoted,
            Quoting::All => true,
        };
        if quote {
            line.push('"');
            line.push_str(&cell.replace('"', "\"\""));
            line.push('"');
        } else {
            line.push_str(cell);
        }
    }
}
