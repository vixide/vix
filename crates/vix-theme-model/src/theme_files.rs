//! Reading the user's theme files: the themes that parse, and the files that
//! do not, each with why (T1128).

use std::path::{Path, PathBuf};

use crate::CustomTheme;

/// Each theme file (`*.json`) in `dir`, parsed, or why it could not be.
fn theme_files(dir: &Path) -> Vec<(PathBuf, Result<CustomTheme, String>)> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let theme = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()));
            out.push((path, theme));
        }
    }
    out
}

/// Load all themes (`*.json`) from `dir`, sorted by name. Unreadable or malformed
/// files are skipped; [`broken_themes`] names them.
#[must_use]
pub fn load_custom_themes(dir: &Path) -> Vec<CustomTheme> {
    let mut out: Vec<CustomTheme> = theme_files(dir)
        .into_iter()
        .filter_map(|(_, theme)| theme.ok())
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The theme files in `dir` that [`load_custom_themes`] skips, each with why it
/// could not be read or parsed, sorted by path (T1128).
#[must_use]
pub fn broken_themes(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out: Vec<(PathBuf, String)> = theme_files(dir)
        .into_iter()
        .filter_map(|(path, theme)| theme.err().map(|error| (path, error)))
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_files_are_named_and_skipped() {
        let dir = std::env::temp_dir().join(format!("vix-theme-model-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("good.json"), r#"{ "name": "good" }"#).unwrap();
        std::fs::write(dir.join("half.json"), "{").unwrap();
        std::fs::write(dir.join("notes.txt"), "{").unwrap();
        let names: Vec<String> = load_custom_themes(&dir)
            .into_iter()
            .map(|t| t.name)
            .collect();
        let broken = broken_themes(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(names, ["good"]);
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].0, dir.join("half.json"));
        assert_ne!(broken[0].1, "");
    }
}
