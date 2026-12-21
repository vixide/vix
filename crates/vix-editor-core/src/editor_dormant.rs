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
