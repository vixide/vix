//! An editor whose syntax parse waits until it is shown (T1039), over
//! [`Code::from_rope_dormant`]: a restored session's background tabs.

use super::{Code, Editor, Result};

impl Editor {
    /// [`Editor::from_rope`] whose syntax parse waits for
    /// [`Editor::wake_syntax`] (T1039, [`Code::from_rope_dormant`]).
    ///
    /// # Errors
    ///
    /// As [`Editor::from_rope`].
    pub fn from_rope_dormant(
        lang: &str,
        text: ropey::Rope,
        theme: Vec<(&str, &str)>,
    ) -> Result<Self> {
        let code = Code::from_rope_dormant(text.clone(), lang, None)
            .or_else(|_| Code::from_rope(text, "text", None))?;
        Ok(Self::with_code(code, theme))
    }

    /// Run a dormant buffer's first parse ([`Code::wake`]) and drop the
    /// highlights drawn without it. `true` when it was dormant.
    pub fn wake_syntax(&mut self) -> bool {
        let woke = self.code.wake();
        if woke {
            self.reset_highlight_cache();
        }
        woke
    }
}

#[cfg(test)]
mod tests {
    use super::Editor;
    use ropey::Rope;

    #[test]
    fn wake_syntax_says_whether_it_woke_and_wakes_once() {
        let mut ed =
            Editor::from_rope_dormant("rust", Rope::from_str("fn main() {}\n"), Vec::new())
                .unwrap();
        assert!(ed.code_ref().is_dormant());
        assert!(ed.wake_syntax(), "a dormant buffer wakes");
        assert!(!ed.code_ref().is_dormant());
        assert!(!ed.wake_syntax(), "a second wake has nothing to do");
    }

    #[test]
    fn a_plain_text_or_ordinary_editor_never_wakes() {
        let mut plain =
            Editor::from_rope_dormant("text", Rope::from_str("words\n"), Vec::new()).unwrap();
        assert!(!plain.wake_syntax());
        let mut ordinary = Editor::new("rust", "fn main() {}\n", Vec::new()).unwrap();
        assert!(!ordinary.wake_syntax());
    }
}
