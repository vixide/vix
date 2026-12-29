//! Following the link at the cursor in an Org buffer: a file (with an optional
//! line), an id, a heading or a web address. A link to a file on another
//! computer is refused (T1127).

use crate::app::{App, Focus};

impl App {
    /// Follow the Org link under the cursor (Org `C-c C-o`): open `file:` links
    /// in the editor (honoring a `::line` suffix), copy web/mail URLs to the
    /// clipboard (a TUI has no browser), and jump to a matching headline for
    /// internal `*Headline` targets.
    pub(super) fn org_follow_link(&mut self) {
        let Some(tab) = self.editor.active_tab() else {
            return;
        };
        let cursor = tab.editor.get_cursor();
        let text = tab.editor.get_content();
        let Some((target, _)) = crate::org::link_at(&text, cursor) else {
            self.status = t!("status.org_no_link").to_string();
            return;
        };
        if target.starts_with("http://")
            || target.starts_with("https://")
            || target.starts_with("mailto:")
        {
            // T542 (Run H): route through the editor's fallback-aware
            // `copy_to_clipboard` (real clipboard, else an in-memory register)
            // instead of the bare `vix_clipboard::set` -- the message
            // below used to claim success unconditionally even when
            // nothing was actually stored anywhere.
            if let Some(t) = self.editor.active_tab_mut() {
                t.editor.copy_to_clipboard(&target);
            }
            self.status = t!("status.org_link_copied", url = target).to_string();
        } else if let Some(id) = target.strip_prefix("id:") {
            let id = id.to_string();
            self.org_follow_id(&id);
        } else if let Some(rest) = target.strip_prefix("file:") {
            let (path, line_no) = rest
                .split_once("::")
                .map_or((rest, None), |(p, n)| (p, n.parse::<usize>().ok()));
            if self.refuse_remote_link(&format!("file:{path}")) {
                return;
            }
            let path = self.resolve(path);
            self.with_jump(|s| {
                if s.open_target(&path)
                    && let Some(n) = line_no
                {
                    let area = s.editor_view();
                    s.editor.goto(n, None, area);
                }
                s.focus = Focus::Editor;
            });
        } else {
            let name = target.trim_start_matches('*').trim().to_lowercase();
            let headlines = crate::org::headlines(&text);
            let hit = headlines
                .iter()
                .find(|(_, _, title)| title.trim().to_lowercase() == name)
                .or_else(|| {
                    headlines
                        .iter()
                        .find(|(_, _, title)| title.to_lowercase().contains(&name))
                })
                .map(|(l, _, _)| *l);
            if let Some(l) = hit {
                if let Some(tab) = self.editor.active_tab_mut() {
                    tab.editor.set_cursor_line(l);
                }
            } else {
                self.status = t!("status.org_no_link_target").to_string();
            }
        }
    }
}
