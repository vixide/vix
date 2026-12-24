//! Org → Archive Subtree: the subtree at the cursor moves to the sibling
//! `<file>_archive` file (Org's default archive location), written as Org
//! 9.8.7 writes it (T1009): a new archive file starts with Org's header, an
//! entry carries Org's `ARCHIVE_*` context properties, and entries are
//! separated by a blank line.

use std::path::{Path, PathBuf};

use crate::geo::Geo;

use super::App;

/// `path` as Org names it in `ARCHIVE_FILE`: the home folder as `~`.
fn org_file_name(path: &Path) -> String {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty() && h != "/");
    // Compared by path components, not as text: on Windows a path joined
    // under the home folder mixes `\` and `/` separators.
    let rest = home.and_then(|h| path.strip_prefix(Path::new(&h)).ok());
    match rest.filter(|r| !r.as_os_str().is_empty()) {
        Some(rest) => {
            let parts: Vec<String> = rest
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            format!("~/{}", parts.join("/"))
        }
        None => path.display().to_string(),
    }
}

/// The archive file's text after appending `entry`: Org's header first when
/// the file is new, a blank line before each later entry.
fn archive_text(existing: &str, from: &Path, entry: &str) -> String {
    let mut out = if existing.is_empty() {
        format!(
            "#    -*- mode: org -*-\n\n\nArchived entries from file {}\n\n\n",
            from.display()
        )
    } else {
        existing.to_string()
    };
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(entry.trim_end_matches('\n'));
    out.push('\n');
    out
}

impl App {
    /// Move the subtree at the cursor into the sibling `<file>_archive` file,
    /// stamped with Org's context (`:ARCHIVE_TIME:`, `:ARCHIVE_FILE:`, …).
    pub(super) fn org_archive_subtree(&mut self) {
        let Some(tab) = self.editor.active_tab_mut() else {
            self.status = t!("status.org_archive_unsaved").to_string();
            return;
        };
        let Some(path) = tab.path.clone() else {
            self.status = t!("status.org_archive_unsaved").to_string();
            return;
        };
        let now = Self::org_timestamp();
        let line = tab.editor.cursor_line();
        let text = tab.editor.get_content();
        let name = org_file_name(&path);
        let Some((rest, entry)) = crate::org::archive_subtree_in(&text, line, &now, &name) else {
            self.status = t!("status.org_not_headline").to_string();
            return;
        };
        let mut archive = path.clone().into_os_string();
        archive.push("_archive");
        let archive = PathBuf::from(archive);
        let written = self.org_read(&archive).and_then(|old| {
            let text = archive_text(old.as_deref().unwrap_or_default(), &path, &entry);
            self.org_replace(&archive, old.as_deref(), &text)
        });
        if let Err(e) = written {
            self.messages
                .error(t!("msg.save_failed", error = e).to_string());
            return;
        }
        let target = line.min(rest.split('\n').count().minus(1));
        let Some(tab) = self.editor.active_tab_mut() else {
            return;
        };
        tab.editor.set_content(&rest);
        tab.editor.set_cursor_line(target);
        tab.dirty = true;
        self.status = t!("status.org_archived", path = archive.display()).to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Org 9.8.7 wrote archiving two entries into a new archive file.
    #[test]
    fn the_archive_file_is_laid_out_as_org_lays_it_out() {
        let from = Path::new("/n/case.org");
        let one = archive_text("", from, "* One\nbody one\n");
        let both = archive_text(&one, from, "* Two");
        assert_eq!(
            both,
            "#    -*- mode: org -*-\n\n\nArchived entries from file /n/case.org\n\n\n\
             * One\nbody one\n\n* Two\n"
        );
        assert_eq!(archive_text("old", from, "* New\n"), "old\n\n* New\n");
    }

    #[test]
    fn the_home_folder_is_named_as_org_names_it() {
        let Ok(home) = std::env::var("HOME") else {
            return;
        };
        if home.is_empty() || home == "/" {
            return;
        }
        let inside = Path::new(&home).join("notes/todo.org");
        assert_eq!(org_file_name(&inside), "~/notes/todo.org");
        assert_eq!(
            org_file_name(Path::new("/elsewhere/x.org")),
            "/elsewhere/x.org"
        );
    }
}
