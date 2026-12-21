//! Waking the tabs on screen (T1039): a tab restored with its syntax parse
//! put off ([`Editor::open_dormant`]) parses the first time it is shown.

use crate::editor::Editor;

impl Editor {
    /// Run the first syntax parse of every tab on screen that is still
    /// waiting for it: the active tab and, when the editor is split, each
    /// pane's tab. Returns how many woke. A host calls it before drawing.
    pub fn wake_shown(&mut self) -> usize {
        let mut shown = self
            .split_root
            .as_ref()
            .map_or_else(Vec::new, crate::pane_tree::Pane::leaf_tabs);
        shown.push(self.active);
        let mut woke = 0usize;
        for i in shown {
            if let Some(tab) = self.tabs.get_mut(i)
                && tab.editor.wake_syntax()
            {
                woke = woke.saturating_add(1);
            }
        }
        woke
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::{Editor, Flags};

    fn files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        (0..3)
            .map(|i| {
                let path = dir.join(format!("f{i}.rs"));
                std::fs::write(&path, format!("fn f{i}() {{}}\n")).unwrap();
                path
            })
            .collect()
    }

    #[test]
    fn tabs_opened_dormant_wait_until_shown_and_others_do_not() {
        let dir = vix_fileops::user_dirs::temp_dir()
            .join(format!("vix-editor-wake-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = files(&dir);
        let mut ed = Editor::new(Flags::LINE_NUMBERS, "    ".into());
        ed.open(&paths[0], false).unwrap();
        ed.open_dormant = true;
        ed.open(&paths[1], false).unwrap();
        ed.open(&paths[2], false).unwrap();
        ed.open_dormant = false;
        let dormant = |ed: &Editor| -> Vec<bool> {
            ed.tabs
                .iter()
                .filter(|t| t.path.is_some())
                .map(|t| t.editor.code_ref().is_dormant())
                .collect()
        };
        assert_eq!(dormant(&ed), [false, true, true]);
        assert_eq!(ed.wake_shown(), 1, "the active tab, the last opened, wakes");
        assert_eq!(dormant(&ed), [false, true, false]);
        assert_eq!(ed.wake_shown(), 0, "nothing left on screen to wake");
        ed.active = ed
            .tabs
            .iter()
            .position(|t| t.path.as_deref().is_some_and(|p| p.ends_with("f1.rs")))
            .unwrap();
        assert_eq!(ed.wake_shown(), 1);
        assert_eq!(dormant(&ed), [false, false, false]);
    }
}
