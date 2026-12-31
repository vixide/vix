//! What a yes to the trust prompt covers (T948): the project files that make
//! Vix run something by themselves, each with its SHA-256. A `git pull` that
//! changes one brings the question back before anything from it runs.
//!
//! Covered are `.vix/settings.toml`, `.vix/env.toml`, `.vix/fhir.json` (it
//! says where FHIR credentials go) and the scripts Vix loads,
//! `.vix/scripts/*.rhai`. direnv and mise keep their own record of what
//! was allowed. A file that is gone asks nothing. Files are read from this
//! machine, as the loaders do, since a remote workspace's are never loaded.

use std::collections::BTreeMap;
use std::path::Path;

use crate::app::App;
use crate::session::Session;

/// How many changed files the prompt names.
const LISTED: usize = 3;

/// The covered files directly in `.vix`.
const COVERED: [&str; 3] = ["settings.toml", "env.toml", "fhir.json"];

/// The covered files under `root` and their SHA-256. One that can't be read
/// has an empty hash: nothing loads from it, and once it can be read it differs.
pub(super) fn present(root: &Path) -> BTreeMap<String, String> {
    let dir = root.join(".vix");
    let mut names: Vec<String> = COVERED
        .iter()
        .filter(|n| dir.join(n).is_file())
        .map(|n| format!(".vix/{n}"))
        .collect();
    if let Ok(entries) = std::fs::read_dir(dir.join("scripts")) {
        names.extend(
            entries
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "rhai") && e.path().is_file())
                .map(|e| format!(".vix/scripts/{}", e.file_name().to_string_lossy())),
        );
    }
    names
        .into_iter()
        .map(|name| {
            let hash = std::fs::read(root.join(&name))
                .map_or_default(|bytes| crate::checksum_tool::sha256_hex_of_bytes(&bytes));
            (name, hash)
        })
        .collect()
}

/// The covered name of `path`, when it is one of `root`'s covered files.
fn covered_name(root: &Path, path: &Path) -> Option<String> {
    let canon = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let dir = canon(path.parent()?);
    let name = path.file_name()?.to_str()?;
    let vix = canon(&root.join(".vix"));
    if dir == vix && COVERED.contains(&name) {
        Some(format!(".vix/{name}"))
    } else if dir == vix.join("scripts") && Path::new(name).extension()? == "rhai" {
        Some(format!(".vix/scripts/{name}"))
    } else {
        None
    }
}

/// `changed` for the prompt: the first few names, with control characters
/// shown as `?` since the repository chose them. `None` when there are none.
pub(super) fn listed(changed: &[String]) -> Option<String> {
    if changed.is_empty() {
        return None;
    }
    let names: Vec<String> = changed
        .iter()
        .take(LISTED)
        .map(|n| n.replace(char::is_control, "?"))
        .collect();
    let more = if changed.len() > LISTED { ", …" } else { "" };
    Some(format!("{}{more}", names.join(", ")))
}

impl App {
    /// The files this workspace was trusted with; `None` when that was not
    /// recorded.
    fn trusted_files(&self) -> Option<BTreeMap<String, String>> {
        let key = self.session_key();
        match &self.session_path {
            Some(path) => Session::trusted_files_from(path, &key),
            None => Session::trusted_files(&key),
        }
    }

    /// Record `files` as what this workspace is trusted with.
    pub(super) fn record_trusted_files(&mut self, files: &BTreeMap<String, String>) {
        let key = self.session_key();
        let stored = match &self.session_path {
            Some(path) => Session::record_trusted_files_to(path, &key, files),
            None => Session::record_trusted_files(&key, files),
        };
        if let Err(e) = stored {
            self.messages
                .warn(t!("msg.session_save_failed", error = e).to_string());
        }
    }

    /// On entering a workspace: ask when a trusted file has changed. One
    /// trusted before Vix recorded its files is recorded as it is now.
    pub(in crate::app) fn check_trusted_files(&mut self) {
        if self.remote_host().is_none()
            && self.trust_decision() == Some(true)
            && self.trusted_files().is_none()
        {
            let files = present(&self.root);
            self.record_trusted_files(&files);
        }
        self.ask_about_changed_files();
    }

    /// The covered files that are new or different since this workspace was
    /// trusted; none when what was trusted is not recorded.
    pub(super) fn changed_trusted_files(&self) -> Vec<String> {
        self.changed_among(present(&self.root))
    }

    /// Those of `files` that are new or different since this workspace was
    /// trusted.
    pub(super) fn changed_among(&self, files: BTreeMap<String, String>) -> Vec<String> {
        if self.remote_host().is_some() {
            return Vec::new();
        }
        let Some(trusted) = self.trusted_files() else {
            return Vec::new();
        };
        files
            .into_iter()
            .filter(|(name, hash)| trusted.get(name) != Some(hash))
            .map(|(name, _)| name)
            .collect()
    }

    /// Open the trust prompt when this workspace was trusted and a covered
    /// file has changed since. Returns whether it did.
    pub(in crate::app) fn ask_about_changed_files(&mut self) -> bool {
        if self.script_trust.is_some()
            || self.trust_decision() != Some(true)
            || self.changed_trusted_files().is_empty()
        {
            return false;
        }
        self.queue_script_trust_prompt_if_any();
        true
    }

    /// Write the active buffer (`App::write_active_now`). A covered file the
    /// user edits and saves here stays trusted, when it was before the save.
    pub(in crate::app) fn write_active_to_disk_with(&mut self, overwrite: bool) -> bool {
        let name = self
            .active_path()
            .and_then(|p| covered_name(&self.root, &p))
            .filter(|_| self.remote_host().is_none() && self.project_scripts_trusted());
        let written = self.write_active_now(overwrite);
        if written
            && let Some(name) = name
            && let Some(mut files) = self.trusted_files()
            && let Some(hash) = present(&self.root).remove(&name)
        {
            files.insert(name, hash);
            self.record_trusted_files(&files);
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::cov4::{app_at, temp};
    use std::path::PathBuf;
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};

    /// A workspace with project settings, and the app a user starts in it.
    fn project(tag: &str) -> PathBuf {
        let dir = temp(tag);
        std::fs::create_dir_all(dir.join(".vix/scripts")).unwrap();
        std::fs::write(dir.join(".vix/settings.toml"), "tab_width = 3\n").unwrap();
        dir
    }

    /// Start Vix there: what `App::start` does about trust.
    fn start(dir: &Path) -> App {
        let mut app = app_at(dir);
        app.maybe_prompt_script_trust();
        app.load_project_settings();
        app
    }

    fn answer(app: &mut App, key: char) {
        app.script_trust_opened_at = None;
        app.on_key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
    }

    fn asked(app: &App) -> Option<Vec<String>> {
        app.script_trust.as_ref().map(|p| p.changed.clone())
    }

    #[test]
    fn a_changed_project_file_asks_again_before_it_applies() {
        let dir = project("trust-changed");
        let mut app = start(&dir);
        assert_eq!(asked(&app), Some(Vec::new()), "asked the first time");
        answer(&mut app, 'y');
        assert_eq!(app.settings.tab_width, 3);

        let app = start(&dir);
        assert_eq!(asked(&app), None, "unchanged: not asked again");
        assert_eq!(app.settings.tab_width, 3);
        assert!(app.workspace_trusted());
        drop(app);

        std::fs::write(dir.join(".vix/settings.toml"), "tab_width = 7\n").unwrap();
        let mut app = start(&dir);
        assert_eq!(asked(&app), Some(vec![".vix/settings.toml".to_string()]));
        let message = app.script_trust.as_ref().unwrap().message();
        assert!(message.contains(".vix/settings.toml"), "{message}");
        assert!(!app.workspace_trusted());
        assert_ne!(app.settings.tab_width, 7, "not applied before the answer");
        answer(&mut app, 'y');
        assert_eq!(app.settings.tab_width, 7);
        assert_eq!(asked(&start(&dir)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_script_asks_and_a_removed_one_does_not() {
        let dir = project("trust-new-script");
        let script = dir.join(".vix/scripts/a.rhai");
        let mut app = start(&dir);
        answer(&mut app, 'y');
        std::fs::write(&script, "// new\n").unwrap();
        std::fs::write(dir.join(".vix/scripts/notes.txt"), "not loaded").unwrap();
        let mut app = start(&dir);
        assert_eq!(asked(&app), Some(vec![".vix/scripts/a.rhai".to_string()]));
        answer(&mut app, 'y');
        std::fs::remove_file(&script).unwrap();
        assert_eq!(asked(&start(&dir)), None);
        // A no is kept, and nothing is trusted.
        std::fs::write(&script, "// other\n").unwrap();
        let mut app = start(&dir);
        answer(&mut app, 'n');
        let app = start(&dir);
        assert_eq!(asked(&app), None);
        assert!(!app.workspace_trusted());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A yes covers what the question was about, not what replaced it since.
    #[test]
    fn a_file_swapped_while_the_question_is_open_asks_again() {
        let dir = project("trust-swapped");
        let mut app = start(&dir);
        std::fs::write(dir.join(".vix/settings.toml"), "tab_width = 7\n").unwrap();
        answer(&mut app, 'y');
        assert_eq!(asked(&app), Some(vec![".vix/settings.toml".to_string()]));
        assert_ne!(app.settings.tab_width, 7);
        answer(&mut app, 'y');
        assert_eq!((asked(&app), app.settings.tab_width), (None, 7));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_workspace_trusted_before_hashes_were_kept_is_taken_as_it_is() {
        let dir = project("trust-legacy");
        let app = app_at(&dir);
        let mut session = app.load_session();
        session.set_scripts_trusted(&app.session_key(), Some(true));
        app.store_session(&session).unwrap();
        let app = start(&dir);
        assert_eq!((asked(&app), app.settings.tab_width), (None, 3));
        std::fs::write(dir.join(".vix/settings.toml"), "tab_width = 7\n").unwrap();
        assert!(asked(&start(&dir)).is_some(), "recorded at the first start");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A yes ends the question even for a file that can't be read, and asks
    /// once it can be.
    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_asks_when_it_becomes_readable() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = project("trust-unreadable");
        let script = dir.join(".vix/scripts/a.rhai");
        std::fs::write(&script, "// hidden\n").unwrap();
        let mode = |m| std::fs::set_permissions(&script, std::fs::Permissions::from_mode(m));
        mode(0o000).unwrap();
        if std::fs::read(&script).is_ok() {
            return; // run as root
        }
        let mut app = start(&dir);
        answer(&mut app, 'y');
        assert_eq!(asked(&app), None);
        mode(0o600).unwrap();
        assert_eq!(
            asked(&start(&dir)),
            Some(vec![".vix/scripts/a.rhai".to_string()])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_to_a_project_that_changed_asks() {
        let dir = project("trust-switch");
        let other = temp("trust-switch-other");
        let mut app = start(&dir);
        answer(&mut app, 'y');
        app.reroot_workspace(&other, &[]);
        assert_eq!(asked(&app), None);
        app.reroot_workspace(&dir, &[]);
        assert_eq!((asked(&app), app.settings.tab_width), (None, 3));
        app.reroot_workspace(&other, &[]);
        std::fs::write(dir.join(".vix/settings.toml"), "tab_width = 7\n").unwrap();
        app.reroot_workspace(&dir, &[]);
        assert!(asked(&app).is_some());
        assert_ne!(app.settings.tab_width, 7);
        answer(&mut app, 'y');
        assert_eq!(app.settings.tab_width, 7);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    /// The user's own edit is not somebody else's change, but it does not
    /// approve one either.
    #[test]
    fn saving_a_trusted_file_in_vix_keeps_it_trusted() {
        let dir = project("trust-own-edit");
        let settings = dir.join(".vix/settings.toml");
        let mut app = start(&dir);
        answer(&mut app, 'y');
        app.open_path(&settings, false);
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        assert!(app.editor.insert_str("# mine\n", area));
        app.run_action("file.save");
        assert!(std::fs::read_to_string(&settings).unwrap().contains("mine"));
        assert!(app.workspace_trusted());
        assert_eq!(asked(&start(&dir)), None);

        // Something else changed too: saving this file trusts neither.
        std::fs::write(dir.join(".vix/scripts/a.rhai"), "// pulled\n").unwrap();
        assert!(app.editor.insert_str("# more\n", area));
        app.run_action("file.save");
        assert!(!app.workspace_trusted());
        assert_eq!(
            asked(&start(&dir)),
            Some(vec![
                ".vix/scripts/a.rhai".to_string(),
                ".vix/settings.toml".to_string()
            ])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_prompt_names_a_few_files_without_control_characters() {
        let names = |n: &[&str]| n.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(listed(&[]), None);
        assert_eq!(listed(&names(&["a\u{1b}[2J"])), Some("a?[2J".into()));
        assert_eq!(
            listed(&names(&["a", "b", "c", "d"])),
            Some("a, b, c, …".into())
        );
    }
}
