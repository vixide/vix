//! Org-roam `[[` link completion, Org-contacts completion, and batch repair of
//! bare `[[Title]]` node links through the Replace in Files preview (T1105).
//!
//! Moved out of `tui/src/app/lsp_dap.rs` to keep `lsp_dap.rs` below its
//! smell-ratchet ceiling. Spec: `crates/vix-roam/spec/wiki-link-completion/index.md`.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

use std::collections::HashMap;
use std::path::PathBuf;

use crate::app::completion::CompletionPopup;
use crate::app::replace_guard::{ReplaceReview, ReviewOrigin};
use crate::app::{App, ReplaceConfirm};
use crate::geo::Geo;

impl App {
    /// Every `.org` file in the project as `(relative-name, content)`,
    /// preferring an open dirty tab's buffer text over disk so previews and
    /// completion reflect unsaved edits.
    fn roam_node_files_live(&self) -> Vec<(String, String)> {
        let mut files = Vec::new();
        for path in &self.file_index {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("org"))
                && let Some(content) = self.note_text(path)
            {
                let name = path
                    .strip_prefix(&self.root)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push((name, content));
            }
        }
        files
    }

    /// Char offset right after the opening `[[` on the active line before the
    /// cursor, plus the partial text typed since `[[`, when the cursor sits
    /// inside an unclosed `[[...` on the current line.
    fn wiki_link_prefix(&self) -> Option<(usize, String)> {
        let tab = self.editor.active_tab()?;
        let cur = tab.editor.get_cursor();
        let code = tab.editor.code_ref();
        let line_idx = code.char_to_line(cur);
        let line_start = code.line_to_char(line_idx);
        let before = code.char_slice(line_start, cur).to_string();
        let open = before.rfind("[[")?;
        let after_open = before.get(open.plus(2)..)?;
        if after_open.contains(']') || after_open.contains('[') {
            return None;
        }
        let anchor = line_start.plus(before.get(..open.plus(2))?.chars().count());
        Some((anchor, after_open.to_string()))
    }

    /// Populate the completion popup with Org-roam nodes, inserting a working
    /// `id:<id>][Title` (or `file:<path>][Title` when the node has no `:ID:`)
    /// link after `[[`, consuming auto-paired `]]` when already present and
    /// disambiguating duplicate node titles with their relative paths (T1105).
    pub(in crate::app) fn open_node_link_completion(&mut self) {
        let has_closing = self.editor.active_tab().is_some_and(|t| {
            let cur = t.editor.get_cursor();
            let code = t.editor.code_ref();
            cur.plus(2) <= code.len_chars() && code.char_slice(cur, cur.plus(2)) == "]]"
        });
        let wiki_ctx = self.wiki_link_prefix();
        let prefix = wiki_ctx
            .as_ref()
            .map_or_else(|| self.word_prefix_before_cursor(), |(_, q)| q.clone());
        let prefix_lc = prefix.to_lowercase();
        let canon_root = crate::authority::current().canonicalize(&self.root).ok();
        let active_rel = self.active_path().and_then(|p| {
            let rel = p
                .strip_prefix(&self.root)
                .ok()
                .or_else(|| canon_root.as_deref().and_then(|r| p.strip_prefix(r).ok()))?;
            Some(rel.to_string_lossy().replace('\\', "/"))
        });

        let files = self.roam_node_files_live();
        let mut nodes = crate::roam::org_nodes(&files);
        let mut counts: HashMap<String, usize> = HashMap::new();
        for node in &nodes {
            let entry = counts.entry(node.title.to_lowercase()).or_insert(0);
            *entry = entry.plus(1);
        }
        nodes.retain(|n| prefix_lc.is_empty() || n.title.to_lowercase().contains(&prefix_lc));
        nodes.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.path.cmp(&b.path)));
        nodes.truncate(200);
        if nodes.is_empty() {
            self.status = t!("status.roam_no_nodes").to_string();
            return;
        }
        let items: Vec<crate::lsp_core::CompletionItem> = nodes
            .into_iter()
            .map(|node| {
                let duplicate = counts.get(&node.title.to_lowercase()).copied().unwrap_or(0) > 1;
                let label = if duplicate {
                    format!("{} ({})", node.title, node.path)
                } else {
                    node.title.clone()
                };
                let rel_path = active_rel.as_deref().map_or_else(
                    || node.path.clone(),
                    |from| crate::roam::relative_org_path(from, &node.path),
                );
                let insert = crate::roam::org_link_insertion(
                    node.id.as_deref(),
                    &rel_path,
                    &node.title,
                    has_closing,
                );
                let mut item = crate::lsp_core::CompletionItem::new(label, insert);
                item.filter_text = Some(node.title);
                item
            })
            .collect();
        if let Some((anchor, query)) = wiki_ctx {
            let popup = CompletionPopup::new(items, false, anchor, &query);
            self.completion = (!popup.visible.is_empty()).then_some(popup);
        } else {
            self.open_completion(items);
        }
    }

    /// Populate the completion popup with contact emails (`mailto: true`) or
    /// contact names (`mailto: false`), compiled from every project `.org`
    /// file's Org-contacts entries. No-op (with a status message) when there
    /// are no matching contacts.
    pub(in crate::app) fn open_org_contact_link_completion(&mut self, mailto: bool) {
        // Append the closing `]]` only when it isn't already there (auto-pair may
        // have inserted it when the user typed `[[`).
        let suffix = self.editor.active_tab().map_or("]]", |t| {
            let cur = t.editor.get_cursor();
            let code = t.editor.code_ref();
            if cur.plus(2) <= code.len_chars() && code.char_slice(cur, cur.plus(2)) == "]]" {
                ""
            } else {
                "]]"
            }
        });
        let contacts = crate::org_contacts::all(&self.roam_node_files());
        let mut items: Vec<crate::lsp_core::CompletionItem> = if mailto {
            contacts
                .iter()
                .filter_map(|c| {
                    let email = c.field("EMAIL")?;
                    Some(crate::lsp_core::CompletionItem::new(
                        format!("{} <{email}>", c.name),
                        format!("{email}][{}{suffix}", c.name),
                    ))
                })
                .collect()
        } else {
            contacts
                .iter()
                .map(|c| {
                    crate::lsp_core::CompletionItem::new(
                        c.name.clone(),
                        format!("{}{suffix}", c.name),
                    )
                })
                .collect()
        };
        items.sort_by(|a, b| a.label.cmp(&b.label));
        items.dedup_by(|a, b| a.label == b.label);
        items.truncate(200);
        if items.is_empty() {
            self.status = t!("status.org_contacts_no_matches").to_string();
            return;
        }
        self.open_completion(items);
    }

    /// Rewrite every unambiguous bare `[[Title]]` Org node link across the
    /// project to `[[id:…][Title]]` (or `[[file:…][Title]]` when the target has
    /// no `:ID:`) through the Replace in Files preview, revertible as one
    /// multi-file edit (T1105).
    pub(in crate::app) fn node_fix_title_links(&mut self) -> bool {
        let files = self.roam_node_files_live();
        let rewrites = crate::roam::rewrite_bare_title_links(&files);
        if rewrites.is_empty() {
            self.status = t!("status.node_no_title_links_to_fix").to_string();
            return false;
        }
        let originals: HashMap<&str, &str> = files
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect();
        let mut plan: Vec<(PathBuf, String)> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut total = 0usize;
        let mut review = ReplaceReview::new(ReviewOrigin::OrgLinks, false);
        for (rel, new_text, count) in rewrites {
            let Some(&orig) = originals.get(rel.as_str()) else {
                continue;
            };
            let full = Self::canonical_target(&self.root.join(&rel));
            lines.push(format!("{rel} ({count})"));
            review.push(count, orig);
            total = total.plus(count);
            plan.push((full, new_text));
        }
        if plan.is_empty() {
            self.status = t!("status.node_no_title_links_to_fix").to_string();
            return false;
        }
        self.replace_confirm = Some(ReplaceConfirm {
            plan,
            replaced: total,
            lines,
            scroll: 0,
        });
        self.replace_review = Some(review);
        true
    }
}

#[cfg(test)]
mod tests {
    use vix_input::{KeyCode, KeyEvent, KeyModifiers};

    use crate::app::cov4::{app_at, temp};

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn org_wiki_completion_writes_id_or_file_link_without_doubling_brackets() {
        let dir = temp("t1105-complete");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(
            dir.join("dragon.org"),
            ":PROPERTIES:\n:ID:       D1\n:END:\n#+title: Dragon\n",
        )
        .unwrap();
        std::fs::write(dir.join("sub/plain.org"), "#+title: Plain\n").unwrap();
        let note = dir.join("index.org");
        std::fs::write(&note, "#+title: Index\n").unwrap();

        for auto_pair in [true, false] {
            let mut app = app_at(&dir);
            app.build_file_index();
            app.settings.typing.auto_pair = auto_pair;
            app.open_initial(&note);
            let end = app.editor.active_tab().unwrap().text().chars().count();
            app.editor.active_tab_mut().unwrap().editor.set_cursor(end);
            app.on_key(key('['));
            app.on_key(key('['));
            assert!(app.completion.is_some(), "popup opens on [[");
            // Select Dragon (first alphabetically).
            app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            let content = app.editor.active_tab().unwrap().text();
            assert!(
                content.contains("[[id:D1][Dragon]]"),
                "auto_pair={auto_pair}: {content:?}"
            );
            assert!(
                !content.contains("]]]]"),
                "auto_pair={auto_pair} must not double brackets: {content:?}"
            );
        }

        // A node without :ID: writes a file: link using its real relative path.
        let mut app = app_at(&dir);
        app.build_file_index();
        app.settings.typing.auto_pair = true;
        app.open_initial(&note);
        let end = app.editor.active_tab().unwrap().text().chars().count();
        app.editor.active_tab_mut().unwrap().editor.set_cursor(end);
        app.on_key(key('['));
        app.on_key(key('['));
        app.on_key(key('P'));
        app.on_key(key('l'));
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let content = app.editor.active_tab().unwrap().text();
        assert!(
            content.contains("[[file:sub/plain.org][Plain]]"),
            "{content:?}"
        );
        assert!(!content.contains("]]]]"), "{content:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_node_titles_are_distinguished_in_completion() {
        let dir = temp("t1105-dup");
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        std::fs::write(
            dir.join("a/dragon.org"),
            ":PROPERTIES:\n:ID:       A1\n:END:\n#+title: Dragon\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("b/dragon.org"),
            ":PROPERTIES:\n:ID:       B1\n:END:\n#+title: Dragon\n",
        )
        .unwrap();
        let note = dir.join("index.org");
        std::fs::write(&note, "#+title: Index\n[[").unwrap();
        let mut app = app_at(&dir);
        app.build_file_index();
        app.open_initial(&note);
        let end = app.editor.active_tab().unwrap().text().chars().count();
        app.editor.active_tab_mut().unwrap().editor.set_cursor(end);
        app.open_node_link_completion();
        let labels: Vec<String> = app
            .completion
            .as_ref()
            .unwrap()
            .visible_items()
            .map(|i| i.label.clone())
            .collect();
        assert!(
            labels.contains(&"Dragon (a/dragon.org)".to_string()),
            "{labels:?}"
        );
        assert!(
            labels.contains(&"Dragon (b/dragon.org)".to_string()),
            "{labels:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn follow_link_prefers_exact_headline_over_substring_match() {
        let dir = temp("t1105-headline");
        let note = dir.join("note.org");
        std::fs::write(
            &note,
            "See [[Dragon]].\n* Dragon lore\nbody\n* Dragon\ntarget\n",
        )
        .unwrap();
        let mut app = app_at(&dir);
        app.build_file_index();
        app.open_initial(&note);
        app.editor.active_tab_mut().unwrap().editor.set_cursor(6);
        app.run_action("org.link.follow");
        assert_eq!(app.editor.active_tab().unwrap().editor.cursor_line(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fix_title_links_previews_rewrites_and_reverts_as_one_change() {
        let dir = temp("t1105-fix");
        std::fs::write(
            dir.join("dragon.org"),
            ":PROPERTIES:\n:ID:       D1\n:END:\n#+title: Dragon\n",
        )
        .unwrap();
        let a = dir.join("a.org");
        let b = dir.join("b.org");
        std::fs::write(&a, "#+title: A\nSee [[Dragon]].\n").unwrap();
        std::fs::write(&b, "#+title: B\nAlso [[Dragon]].\n").unwrap();

        let mut app = app_at(&dir);
        app.build_file_index();
        app.run_action("node.fix_links");
        assert!(app.replace_confirm.is_some(), "preview opens");
        app.on_key(key('y'));
        assert!(app.replace_confirm.is_none());
        assert_eq!(
            std::fs::read_to_string(&a).unwrap(),
            "#+title: A\nSee [[id:D1][Dragon]].\n"
        );
        assert_eq!(
            std::fs::read_to_string(&b).unwrap(),
            "#+title: B\nAlso [[id:D1][Dragon]].\n"
        );

        app.run_action("lsp.revert_workspace_edit");
        assert_eq!(
            std::fs::read_to_string(&a).unwrap(),
            "#+title: A\nSee [[Dragon]].\n"
        );
        assert_eq!(
            std::fs::read_to_string(&b).unwrap(),
            "#+title: B\nAlso [[Dragon]].\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
