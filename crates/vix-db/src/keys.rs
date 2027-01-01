//! Routing keys to the views, and writing the files they save (T1099).

use std::path::Path;

use vix_i18n::t;
use vix_input::{KeyCode, KeyEvent};

use crate::{Browser, Outcome, Pages, View};

impl Browser {
    /// Route a key to the current view.
    ///
    /// Clears the one-line [`Browser::message`] first, so a message lives
    /// exactly until the next key press. `pages` are the pane heights from
    /// the latest layout (see [`Pages`]).
    pub fn handle_key(&mut self, key: KeyEvent, pages: Pages) -> Outcome {
        self.message = None;
        if key.code != KeyCode::Enter {
            self.overwrite = None;
        }
        if self.held.is_some() {
            return self.key_question(key);
        }
        if self.compare.is_some() {
            return self.key_compare(key, pages.results);
        }
        let outcome = match self.view {
            View::Connections => self.key_connections(key),
            View::Form => self.key_form(key),
            View::Password => self.key_password(key),
            View::Workbench if self.row_filter.open => self.key_row_filter(key),
            View::Workbench => self.key_workbench(key, pages),
            View::History | View::Saved => self.key_query_list(key),
            View::SaveName => self.key_save_name(key),
            View::Confirm => self.key_confirm(key),
            View::Cell => self.key_cell(key),
            View::Export => self.key_export(key),
            View::Log => self.key_log(key),
            View::Erd => self.key_erd(key),
            View::Ask => self.key_ask(key),
            View::Params => self.key_params(key),
            View::Import => self.key_import(key),
            View::CellEdit => self.key_cell_edit(key),
        };
        // Closing drops the connection, and with it staged changes and any
        // open transaction.
        if outcome == Outcome::Close && !self.request_close() {
            return Outcome::Consumed;
        }
        outcome
    }

    /// Write `text` to `path` if [`may_write`] allows it, and say
    /// how that went. Returns whether it was written.
    pub(crate) fn save_text(&mut self, path: &str, text: &str) -> bool {
        if !may_write(&mut self.overwrite, &mut self.message, path) {
            return false;
        }
        let written = std::fs::write(path, text);
        self.message = Some(match &written {
            Ok(()) => t!("msg.db_exported", path = path).to_string(),
            Err(e) => e.to_string(),
        });
        written.is_ok()
    }
}

/// Whether `path`, typed on a save prompt, may be written now. A name is
/// required; a file, or a folder with something in it, that is already there is
/// replaced only by a second Enter in a row, which `message` asks for.
/// `overwrite` is [`Browser`]'s field: the path that was asked about.
pub(crate) fn may_write(
    overwrite: &mut Option<String>,
    message: &mut Option<String>,
    path: &str,
) -> bool {
    if path.is_empty() {
        *message = Some(t!("msg.db_path_required").to_string());
        return false;
    }
    let asked = overwrite.take().is_some_and(|p| p == path);
    let target = Path::new(path);
    let taken = match std::fs::read_dir(target) {
        Ok(mut entries) => entries.next().is_some(),
        Err(_) => target.exists(),
    };
    if asked || !taken {
        return true;
    }
    *overwrite = Some(path.to_string());
    *message = Some(t!("msg.db_overwrite", path = path).to_string());
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{family, press, preview};

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-db-keys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_existing_file_is_replaced_only_by_a_second_enter() {
        let dir = scratch("overwrite");
        let out = dir.join("out.sql").display().to_string();
        let mut b = family(false);
        preview(&mut b, "parent");
        std::fs::write(&out, "mine").unwrap();
        let asked = Some(t!("msg.db_overwrite", path = out).to_string());
        b.open_export();
        b.export_path = out.clone();
        press(&mut b, KeyCode::Enter);
        assert_eq!((&b.message, b.view), (&asked, View::Export));
        // Another key in between asks again.
        press(&mut b, KeyCode::Right);
        press(&mut b, KeyCode::Enter);
        assert_eq!((&b.message, b.view), (&asked, View::Export));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "mine");
        press(&mut b, KeyCode::Enter);
        assert_eq!(b.view, View::Workbench);
        assert_ne!(std::fs::read_to_string(&out).unwrap(), "mine");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_folder_with_something_in_it_asks() {
        let dir = scratch("overwrite-dir");
        let (mut overwrite, mut message) = (None, None);
        let mut may = |path: &str| may_write(&mut overwrite, &mut message, path);
        let folder = dir.join("out");
        let path = folder.display().to_string();
        assert!(!may(""));
        assert!(may(&path));
        std::fs::create_dir(&folder).unwrap();
        assert!(may(&path));
        std::fs::write(folder.join("t.csv"), "x").unwrap();
        assert!(!may(&path));
        assert!(may(&path));
        assert!(!may(&path), "one yes covers one save");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
