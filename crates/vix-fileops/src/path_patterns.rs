//! Lists of path globs, such as the settings that mark files read-only or
//! ephemeral.

use std::path::{Path, PathBuf};

/// A list of path globs, such as the `read_only_paths` and `ephemeral_paths`
/// settings (T662). `~/` at the start of a pattern means the home directory
/// (`HOME`, else `USERPROFILE`), `**` spans directories, and an invalid pattern
/// is skipped rather than failing the whole list.
#[derive(Debug, Clone, Default)]
pub struct PathPatterns(globset::GlobSet);

/// Pick `$HOME`, falling back to `$USERPROFILE`.
pub(crate) fn home_dir_from(
    home: Option<std::ffi::OsString>,
    userprofile: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    home.or(userprofile).map(PathBuf::from)
}

impl PathPatterns {
    /// Compile `patterns`.
    #[must_use]
    pub fn new<S: AsRef<str>>(patterns: &[S]) -> Self {
        let home = home_dir_from(std::env::var_os("HOME"), std::env::var_os("USERPROFILE"));
        let mut set = globset::GlobSetBuilder::new();
        for pattern in patterns {
            let pattern = pattern.as_ref();
            let expanded = match (pattern.strip_prefix("~/"), &home) {
                (Some(rest), Some(home)) => format!("{}/{rest}", home.to_string_lossy()),
                _ => pattern.to_string(),
            };
            if let Ok(glob) = globset::GlobBuilder::new(&expanded)
                .literal_separator(true)
                .build()
            {
                set.add(glob);
            }
        }
        Self(set.build().unwrap_or_default())
    }

    /// Whether `path` matches any pattern.
    #[must_use]
    pub fn matches(&self, path: &Path) -> bool {
        self.0.is_match(path)
    }
}
