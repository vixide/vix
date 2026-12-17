//! Export Selected Rows to a file (T1052): `grid.export_rows` takes the
//! open grid's header and action rows, asks for a path seeded with
//! `<stem>-rows.csv` in the project folder, and writes CSV (RFC 4180
//! quoting), or TSV for a `.tsv` name, through the workspace authority
//! with a crash-safe write. An existing file is replaced only after a yes
//! (`overwrite.rs`); the result is reported in Messages.
//! `grid.export_rows_tab` keeps the old behavior: the CSV in a new tab.

use std::path::Path;

use vix_data_grid::{GridAction, Surface};

use super::{App, Confirm, ConfirmKind, Prompt, PromptKind};

/// How many numbered names the seed tries after `<stem>-rows.csv`.
const SEED_TRIES: u32 = 99;

/// The rows taken when Export Selected Rows was chosen, waiting for the
/// path: a later move of the cursor or selection does not change them.
#[derive(Debug)]
pub(super) struct PendingExport {
    /// The header texts.
    header: Vec<String>,
    /// The rows, in the order shown.
    rows: Vec<Vec<String>>,
}

impl App {
    /// `grid.export_rows`: take the open grid's rows and ask where to
    /// write them.
    pub(super) fn ask_grid_export(&mut self) {
        let Some(grid) = self.open_grid() else {
            self.status = t!("status.grid_none_open").to_string();
            return;
        };
        if let Some(reason) = vix_data_grid::refusal(&*grid, GridAction::ExportRows) {
            self.status = t!(reason).to_string();
            return;
        }
        let surface = grid.surface();
        let pending = PendingExport {
            header: grid.headers(),
            rows: grid.action_rows(),
        };
        self.grid_host.export = Some(pending);
        let seed = self.grid_export_seed(surface);
        self.prompt = Some(
            Prompt::new(PromptKind::GridExport, t!("prompt.grid_export").to_string())
                .with_input(seed),
        );
    }

    /// The name the export prompt starts with: `<stem>-rows.csv` in the
    /// project folder, numbered (`-rows-2.csv`) past names already taken.
    /// The stem is the file a Table Editor or Column View shows, or the
    /// table the results grid previews; `table`, `columns` or `results`
    /// otherwise.
    fn grid_export_seed(&self, surface: Surface) -> String {
        let file_stem = || {
            self.editor
                .active_tab()
                .and_then(|t| t.path.as_deref())
                .and_then(Path::file_stem)
                .map(|s| s.to_string_lossy().into_owned())
        };
        let stem = match surface {
            Surface::TableEditor => file_stem().unwrap_or_else(|| "table".to_string()),
            Surface::ColumnView => file_stem().unwrap_or_else(|| "columns".to_string()),
            _ => self
                .db_results_table()
                .unwrap_or_else(|| "results".to_string()),
        };
        let stem = safe_stem(&stem);
        let auth = crate::authority::current();
        let first = format!("{stem}-rows.csv");
        std::iter::once(first.clone())
            .chain((2..=SEED_TRIES).map(|n| format!("{stem}-rows-{n}.csv")))
            .find(|name| !auth.exists(&self.root.join(name)))
            .unwrap_or(first)
    }

    /// The table the results grid previews.
    #[cfg(feature = "sql")]
    fn db_results_table(&self) -> Option<String> {
        self.db
            .as_ref()
            .and_then(crate::db::Browser::results_table)
            .map(str::to_string)
    }

    /// Without the database workbench there is no results grid.
    #[cfg(not(feature = "sql"))]
    fn db_results_table(&self) -> Option<String> {
        self.db.as_ref().and(None)
    }

    /// The export prompt was answered: write there, or ask first when the
    /// file exists.
    pub(super) fn accept_grid_export(&mut self, input: &str) {
        let raw = input.trim();
        if raw.is_empty() || self.grid_host.export.is_none() {
            self.grid_host.export = None;
            self.status = t!("status.grid_export_cancelled").to_string();
            return;
        }
        let path = self.resolve(raw);
        if !self.export_writable(&path) {
            self.grid_host.export = None;
            let note = t!("msg.replace_read_only_skipped", path = path.display()).to_string();
            self.messages.error(note.clone());
            self.status = note;
            return;
        }
        let auth = crate::authority::current();
        let is_link = auth.symlink_metadata(&path).is_ok_and(|m| m.is_symlink());
        if is_link || auth.exists(&path) {
            self.confirm = Some(Confirm {
                message: t!("confirm.save_as_overwrite", path = path.display()).to_string(),
                paths: vec![path],
                kind: ConfirmKind::GridExportOverwrite,
            });
            return;
        }
        self.write_grid_export(&path);
    }

    /// Whether the export may write `path`: no `read_only_paths` pattern
    /// matches it (as files opened from there are locked), the file is not
    /// read-only, and the nearest folder of it that exists is writable.
    fn export_writable(&self, path: &Path) -> bool {
        if self
            .editor
            .read_only_paths
            .matches(&App::canonical_target(path))
        {
            return false;
        }
        let auth = crate::authority::current();
        if auth.metadata(path).is_ok_and(|m| m.readonly) {
            return false;
        }
        path.ancestors()
            .skip(1)
            .find_map(|dir| auth.metadata(dir).ok())
            .is_some_and(|m| m.is_dir() && !m.readonly)
    }

    /// Write the pending rows to `path` (TSV for a `.tsv` name, else CSV),
    /// crash-safe, and say so in Messages.
    pub(super) fn write_grid_export(&mut self, path: &Path) {
        let Some(pending) = self.grid_host.export.take() else {
            return;
        };
        let text = export_text(path, &pending.header, &pending.rows);
        match crate::authority::current().write_atomic(path, text.as_bytes()) {
            Ok(()) => {
                let note = t!(
                    "msg.grid_exported_file",
                    path = path.display(),
                    count = pending.rows.len()
                )
                .to_string();
                self.messages.info(note.clone());
                self.status = note;
                self.explorer.rebuild();
            }
            Err(e) => {
                let note =
                    t!("msg.grid_export_failed", path = path.display(), error = e).to_string();
                self.messages.error(note.clone());
                self.status = note;
            }
        }
    }
}

/// The file's text: TSV when `path` ends in `.tsv` (any case), else CSV.
fn export_text(path: &Path, header: &[String], rows: &[Vec<String>]) -> String {
    let tsv = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tsv"));
    if tsv {
        vix_data_grid::tsv_file(header, rows)
    } else {
        vix_data_grid::csv(header, rows)
    }
}

/// `stem` with anything but letters, digits, `-`, `_` and `.` turned into
/// `_`, so a table name never adds a folder or an odd character.
fn safe_stem(stem: &str) -> String {
    let out: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let out = out.trim_start_matches('.').to_string();
    if out.is_empty() {
        "rows".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests;
