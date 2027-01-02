//! `vix --notebook-text` (T804): a notebook as plain text on the terminal.

use std::path::Path;

/// `--notebook-text` (T804): the notebook at `path` as plain text, or why it cannot be read.
pub(crate) fn notebook_text(path: &Path) -> Result<String, String> {
    use vix_jupyter_core::ansi::visible_controls;
    use vix_jupyter_core::notebook::{self, MAX_NOTEBOOK_BYTES, Notebook};
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if usize::try_from(size).map_or(true, |s| s > MAX_NOTEBOOK_BYTES) {
        return Err(notebook::NotebookError::TooLarge.to_string());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    // The text goes straight to a terminal, so nothing in the file may drive it.
    Notebook::parse(&text)
        .map(|nb| visible_controls(&notebook::plain_text(&nb)))
        .map_err(|e| visible_controls(&e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notebook_text_prints_cells_or_says_why_not() {
        let dir =
            vix_fileops::user_dirs::temp_dir().join(format!("vix-nbtext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let nb = dir.join("a.ipynb");
        std::fs::write(
            &nb,
            "{\"cells\": [{\"cell_type\": \"code\", \"execution_count\": 2, \"metadata\": {}, \"outputs\": [], \"source\": [\"1 + 1\"]}], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 4}",
        )
        .unwrap();
        assert_eq!(notebook_text(&nb).unwrap(), "# %% [code] In[2]\n1 + 1\n");
        let old = dir.join("old.ipynb");
        std::fs::write(
            &old,
            "{\"cells\": [], \"nbformat\": 3, \"nbformat_minor\": 0}",
        )
        .unwrap();
        assert!(notebook_text(&old).unwrap_err().contains("3.0"));
        assert!(notebook_text(&dir.join("missing.ipynb")).is_err());
        let hostile = dir.join("hostile.ipynb");
        std::fs::write(
            &hostile,
            "{\"cells\": [{\"cell_type\": \"raw\", \"metadata\": {}, \"source\": [\"\\u001b[6n \\u009b6n\"]}], \"metadata\": {}, \"nbformat\": 4, \"nbformat_minor\": 4}",
        )
        .unwrap();
        assert_eq!(
            notebook_text(&hostile).unwrap(),
            "# %% [raw]\n␛[6n \u{fffd}6n\n"
        );
        let (_, path) =
            crate::cli::try_parse_from(["vix", "--notebook-text", nb.to_str().unwrap()]).unwrap();
        assert_eq!(path.as_deref(), Some(nb.as_path()));
        let (c, path) = crate::cli::try_parse_from(["vix", "--tutor"]).unwrap();
        assert!(c.tutor && path.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
