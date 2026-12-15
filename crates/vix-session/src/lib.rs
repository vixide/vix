//! Per-workspace editor session, persisted with [`confy`].
//!
//! The session records the open files, the focused tab, and each tab's cursor
//! position for every workspace root Vix has been used in, so relaunching in the
//! same directory (with no file given on the command line) reopens what was
//! there. It lives next to `Settings` (`vix-settings`) in the config
//! directory as `session.toml`, but is a separate file so it can be cleared
//! without touching preferences.
//!
//! ```
//! use vix_session::{Session, WorkspaceSession};
//!
//! let mut s = Session::default();
//! assert!(s.workspace("/tmp/proj").is_none());
//! s.set_workspace(WorkspaceSession {
//!     root: "/tmp/proj".into(),
//!     files: vec!["/tmp/proj/a.rs".into()],
//!     active: 0,
//!     cursors: vec![12],
//!     ..Default::default()
//! });
//! assert_eq!(s.workspace("/tmp/proj").unwrap().files.len(), 1);
//! ```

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

use serde::{Deserialize, Serialize};

mod grid_widths;

pub use grid_widths::{GRID_WIDTHS_KEY, GridWidthsRecord};

/// Application name used by [`confy`] to locate the config directory (matches
/// [`Settings`](crate::settings::Settings)).
const APP_NAME: &str = "vix";

/// Config file stem for the session (`session.toml`).
const SESSION_NAME: &str = "session";

/// How many workspaces' sessions to retain (most-recently-saved first). Older
/// ones are dropped so the file does not grow without bound.
const MAX_WORKSPACES: usize = 50;

/// The saved sessions for every workspace Vix has been used in.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// One entry per workspace root, most-recently-saved first.
    pub workspaces: Vec<WorkspaceSession>,
    /// Remote workspaces opened with **File → Open Remote…** or `vix
    /// ssh://…` (T713), as canonical `ssh://` names, most recent first and
    /// at most [`MAX_RECENT_REMOTES`]. No secret is ever part of one.
    pub recent_remotes: Vec<String>,
}

/// How many remote names [`Session::recent_remotes`] keeps.
pub const MAX_RECENT_REMOTES: usize = 10;

/// The top-level `session.toml` key holding the Vix version whose release
/// notes the user last saw (T826, **Help → What's New**). It sits outside
/// [`Session`]'s fields, which are fixed by the published 3.x API; read it
/// with [`Session::last_seen_version_from`], write it with
/// [`Session::record_seen_version_to`], and [`Session::save_to`] keeps it.
pub const LAST_SEEN_VERSION_KEY: &str = "last_seen_version";

/// The top-level `session.toml` key holding every workspace's bookmarks
/// (T936), an array of tables with the workspace `root` beside each
/// [`BookmarkRecord`]'s fields. Like [`LAST_SEEN_VERSION_KEY`] it sits
/// outside [`Session`]'s fields, which are fixed by the published 3.x API:
/// read it with [`Session::bookmarks_from`], write it with
/// [`Session::record_bookmarks_to`], and [`Session::save_to`] keeps it.
pub const BOOKMARKS_KEY: &str = "bookmarks";

/// One saved bookmark (T936): a file, a 1-based line and column, and the
/// optional mnemonic (`0`–`9` or `A`–`Z`) that `IntelliJ`'s **Toggle
/// Bookmark with Mnemonic** gives it. Build one with [`BookmarkRecord::new`].
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BookmarkRecord {
    /// Absolute path of the bookmarked file.
    pub path: String,
    /// 1-based line.
    pub line: usize,
    /// 1-based column.
    pub col: usize,
    /// The bookmark's mnemonic, if it has one.
    pub mnemonic: Option<char>,
}

impl BookmarkRecord {
    /// A bookmark on `path` at `line` and `col`, with `mnemonic` when
    /// it has one.
    #[must_use]
    pub fn new(path: impl Into<String>, line: usize, col: usize, mnemonic: Option<char>) -> Self {
        BookmarkRecord {
            path: path.into(),
            line,
            col,
            mnemonic,
        }
    }
}

/// The top-level `session.toml` key holding every workspace's changelists
/// (T941), an array of tables with the workspace `root` beside each
/// [`ChangelistRecord`]'s fields. A key beside [`Session`]'s fields, like
/// [`BOOKMARKS_KEY`]: read it with [`Session::changelists_from`], write it
/// with [`Session::record_changelists_to`], and every other write keeps it.
pub const CHANGELISTS_KEY: &str = "changelists";

/// One saved changelist (T941): its name (empty for the default list), the
/// workspace-relative files assigned to it and the files its last shelve
/// stashed. Build one with [`ChangelistRecord::new`].
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangelistRecord {
    /// The list's name; empty for the default list.
    pub name: String,
    /// Workspace-relative paths assigned to the list.
    pub files: Vec<String>,
    /// Workspace-relative paths on the list's shelf.
    pub shelved: Vec<String>,
}

impl ChangelistRecord {
    /// A changelist named `name` with its `files` and `shelved` files.
    #[must_use]
    pub fn new(name: impl Into<String>, files: Vec<String>, shelved: Vec<String>) -> Self {
        ChangelistRecord {
            name: name.into(),
            files,
            shelved,
        }
    }
}

/// One row of the [`CHANGELISTS_KEY`] array: a changelist and its workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct StoredChangelist {
    /// The workspace key (`WorkspaceSession::root`) the list belongs to.
    root: String,
    /// See [`ChangelistRecord::name`].
    name: String,
    /// See [`ChangelistRecord::files`]; left out when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
    /// See [`ChangelistRecord::shelved`]; left out when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shelved: Vec<String>,
}

/// One row of the [`BOOKMARKS_KEY`] array: a bookmark and its workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct StoredBookmark {
    /// The workspace key (`WorkspaceSession::root`) the bookmark belongs to.
    root: String,
    /// See [`BookmarkRecord::path`].
    path: String,
    /// See [`BookmarkRecord::line`].
    line: usize,
    /// See [`BookmarkRecord::col`].
    col: usize,
    /// See [`BookmarkRecord::mnemonic`]; left out when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    mnemonic: Option<char>,
}

/// The keys of `session.toml` that live beside [`Session`]'s own fields.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Extras {
    /// See [`LAST_SEEN_VERSION_KEY`].
    last_seen_version: Option<String>,
    /// See [`BOOKMARKS_KEY`].
    bookmarks: Vec<StoredBookmark>,
    /// See [`CHANGELISTS_KEY`].
    changelists: Vec<StoredChangelist>,
    /// See [`GRID_WIDTHS_KEY`].
    grid_widths: Vec<grid_widths::StoredGridWidths>,
}

impl Extras {
    /// The extra keys `path` holds; none when it is missing or unreadable.
    fn read(path: &std::path::Path) -> Extras {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str::<Extras>(&text).ok())
            .unwrap_or_default()
    }
}

/// What [`Session::save_to`] writes: the session plus the extra keys.
#[derive(Serialize)]
struct Stored<'a> {
    /// See [`LAST_SEEN_VERSION_KEY`]; left out when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    last_seen_version: Option<String>,
    /// The session's own fields, at the top level of the file.
    #[serde(flatten)]
    session: &'a Session,
    /// See [`BOOKMARKS_KEY`]; left out when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bookmarks: Vec<StoredBookmark>,
    /// See [`CHANGELISTS_KEY`]; left out when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    changelists: Vec<StoredChangelist>,
    /// See [`GRID_WIDTHS_KEY`]; left out when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    grid_widths: Vec<grid_widths::StoredGridWidths>,
}

/// One workspace's restorable editor state.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceSession {
    /// Absolute workspace root path this session belongs to.
    pub root: String,
    /// Open file paths (absolute), in tab order.
    pub files: Vec<String>,
    /// Index of the focused tab within `files`.
    pub active: usize,
    /// Cursor character offset per file, parallel to `files`.
    pub cursors: Vec<usize>,
    /// First visible line (vertical scroll) per file, parallel to `files`.
    /// `#[serde(default)]` lets older sessions (without it) still load.
    pub scrolls: Vec<usize>,
    /// Split-pane layout to restore, or `None` for a single pane.
    pub split: Option<SplitSession>,
    /// How many times this workspace has been opened (for frecency ranking).
    /// `#[serde(default)]` lets older sessions load with 0.
    #[serde(default)]
    pub visits: u32,
    /// Unix seconds of the last open (for frecency ranking); 0 if unknown.
    #[serde(default)]
    pub last_visit: i64,

    // ----- project task-runner state (`vix-tasks` wiring) -----------------
    //
    // The private, per-user half of the two-tier persistence model (the
    // shareable half is the host's `.vix/project.toml`, outside this crate).
    // Kept as plain fields rather than a `vix_tasks::lifecycle::
    // LifecycleCommands`/history struct so this crate stays a leaf with no
    // dependency on the `vix-tasks` feature crate; the host converts at
    // the call site. `#[serde(default)]` (redundant with the struct-level
    // attribute, kept for documentation) lets older `session.toml` files
    // without these fields still load.
    /// Cached (previously resolved or user-edited) lifecycle commands,
    /// mirroring `vix_tasks::lifecycle::LifecycleCommands`'s six slots.
    /// Takes precedence over the project-type default and the
    /// `.vix/project.toml` override, so an edited command sticks.
    #[serde(default)]
    pub project_cmd_configure: Option<String>,
    /// See [`WorkspaceSession::project_cmd_configure`].
    #[serde(default)]
    pub project_cmd_compile: Option<String>,
    /// See [`WorkspaceSession::project_cmd_configure`].
    #[serde(default)]
    pub project_cmd_test: Option<String>,
    /// See [`WorkspaceSession::project_cmd_configure`].
    #[serde(default)]
    pub project_cmd_install: Option<String>,
    /// See [`WorkspaceSession::project_cmd_configure`].
    #[serde(default)]
    pub project_cmd_package: Option<String>,
    /// See [`WorkspaceSession::project_cmd_configure`].
    #[serde(default)]
    pub project_cmd_run: Option<String>,
    /// Command run history for the `configure` lifecycle slot, most-recent
    /// last. Each lifecycle slot keeps its own separate history, so cycling
    /// through past commands at one slot's prompt never shows another
    /// slot's commands.
    #[serde(default)]
    pub project_history_configure: Vec<String>,
    /// See [`WorkspaceSession::project_history_configure`].
    #[serde(default)]
    pub project_history_compile: Vec<String>,
    /// See [`WorkspaceSession::project_history_configure`].
    #[serde(default)]
    pub project_history_test: Vec<String>,
    /// See [`WorkspaceSession::project_history_configure`].
    #[serde(default)]
    pub project_history_install: Vec<String>,
    /// See [`WorkspaceSession::project_history_configure`].
    #[serde(default)]
    pub project_history_package: Vec<String>,
    /// See [`WorkspaceSession::project_history_configure`].
    #[serde(default)]
    pub project_history_run: Vec<String>,
    /// The most recently run project command of any kind (a lifecycle
    /// command or a named task), for "repeat last task".
    #[serde(default)]
    pub project_last_command: Option<String>,

    // ----- vix-script workspace trust (T132) -------------------------------
    /// Whether this workspace's `.vix/scripts/` project scripts are trusted
    /// to load: `None` = not yet asked, `Some(true)` = trusted,
    /// `Some(false)` = declined. Global scripts (`Settings::scripts_dir()`)
    /// carry no such flag — they're always trusted, since the user put them
    /// there directly rather than a repo's own author. `#[serde(default)]`
    /// lets an older `session.toml` (predating this field) still load, as
    /// `None` — the safe "not yet asked" state, not silently trusted.
    #[serde(default)]
    pub scripts_trusted: Option<bool>,

    // ----- remote workspace trust (T714) ------------------------------------
    /// Whether this *remote* workspace (its `root` is an `ssh://` name, so
    /// the decision is per host and path) is trusted to run project-defined
    /// code: tasks, run configurations, language servers, the debugger,
    /// Prettier from its `node_modules`. `None` = not yet asked, the safe
    /// default an older `session.toml` loads as; `Some(false)` = declined
    /// (restricted mode). Unused for a local workspace.
    #[serde(default)]
    pub remote_trusted: Option<bool>,

    // ----- Jupyter evaluation trust (T734f) ---------------------------------
    /// Whether Org `src` blocks in this workspace run in a Jupyter kernel
    /// without asking first: `Some(true)` once the user answered "always in
    /// this workspace" to the run confirmation. `None` (the default, and
    /// what an older `session.toml` loads as) keeps asking. It also lets the
    /// workspace's own kernelspecs (`.venv/share/jupyter/kernels`) be used.
    #[serde(default)]
    pub jupyter_trusted: Option<bool>,

    // ----- ACP agent session (T635) -----------------------------------------
    /// The `ai_agents` command line of the last Agent Client Protocol agent
    /// started here. Paired with [`Self::acp_session`]; the command is
    /// re-checked against the current `ai_agents` before it is ever run.
    #[serde(default)]
    pub acp_agent: Option<String>,
    /// That agent's session id, so **AI → Resume Agent** can reload the
    /// conversation after Vix restarts. An id is not a secret and grants
    /// nothing by itself.
    #[serde(default)]
    pub acp_session: Option<String>,

    // ----- debugger breakpoints (T617) -------------------------------------
    /// The line breakpoints set in this workspace, so they survive a restart.
    /// Written on exit from the host's breakpoint table and restored at
    /// startup; an older `session.toml` loads with none.
    #[serde(default)]
    pub breakpoints: Vec<BreakpointRecord>,
    /// The function breakpoints set in this workspace (see
    /// [`Self::breakpoints`]).
    #[serde(default)]
    pub function_breakpoints: Vec<FunctionBreakpointRecord>,
}

/// One saved line breakpoint (T617): a file, a 1-based line and the optional
/// condition, hit condition and log message of the DAP `SourceBreakpoint`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BreakpointRecord {
    /// Absolute path of the file the breakpoint is in.
    pub path: String,
    /// 1-based line.
    pub line: usize,
    /// Condition expression, if any.
    pub condition: Option<String>,
    /// Hit-count condition, if any.
    pub hit_condition: Option<String>,
    /// Log message (makes it a logpoint), if any.
    pub log_message: Option<String>,
}

/// One saved function breakpoint (T617).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FunctionBreakpointRecord {
    /// The function's name, as the adapter resolves it.
    pub name: String,
    /// Condition expression, if any.
    pub condition: Option<String>,
}

/// A restorable split layout: the pane tree plus the focused leaf (in-order).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitSession {
    /// The pane tree (leaves index into `files`).
    pub tree: PaneNode,
    /// In-order index of the focused leaf.
    pub focused: usize,
}

/// A serializable mirror of the editor's pane tree. Leaves carry a **file index**
/// (position in [`WorkspaceSession::files`]) so the layout survives across runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PaneNode {
    /// A pane showing the file at this index in `files`.
    Leaf(usize),
    /// A split of two child panes.
    Split {
        /// `"vertical"` or `"horizontal"`.
        dir: String,
        /// Percent for the first child.
        ratio: u16,
        /// First child (left / top).
        first: Box<PaneNode>,
        /// Second child (right / bottom).
        second: Box<PaneNode>,
    },
}

impl Default for PaneNode {
    /// A fresh layout is a single pane showing the first buffer (index 0).
    fn default() -> Self {
        PaneNode::Leaf(0)
    }
}

impl Session {
    /// Load the saved sessions, falling back to an empty set on any error.
    #[must_use]
    pub fn load() -> Session {
        vix_fileops::user_dirs::load(APP_NAME, SESSION_NAME).unwrap_or_default()
    }

    /// Load sessions from an explicit file, falling back to an empty set on
    /// any error (missing file, parse failure, …). Used by tests and
    /// embedders that keep a session file outside the user's config
    /// directory (T132); [`Session::load`] is the normal entry point.
    #[must_use]
    pub fn load_from(path: &std::path::Path) -> Session {
        confy::load_path(path).unwrap_or_default()
    }

    /// Load the saved sessions **without ever writing**: unlike
    /// [`Session::load`] (whose `confy` call creates a default file when none
    /// exists), a missing or unreadable file just yields an empty set. Used by
    /// the read-only `vix --mcp` server (T731).
    #[must_use]
    pub fn load_existing() -> Session {
        vix_fileops::user_dirs::config_file(APP_NAME, SESSION_NAME)
            .filter(|path| path.is_file())
            .map_or_default(|path| Self::load_existing_from(&path))
    }

    /// [`Session::load_existing`] for an explicit file: parsed directly, never
    /// created, empty on any error.
    #[must_use]
    pub fn load_existing_from(path: &std::path::Path) -> Session {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Persist the sessions to the config directory. `session.toml` can
    /// carry mildly sensitive content (open-file paths reveal project
    /// structure; a cached `project_cmd_*` could embed a secret in a custom
    /// build command), so on Unix it's narrowed to owner-only after each
    /// save (T133) — best-effort, same caveat as `Settings::save`: `confy`
    /// gives no hook to choose the mode as the file is made, only after.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written/serialized.
    pub fn save(&self) -> Result<(), confy::ConfyError> {
        self.save_to(&Self::user_file()?)
    }

    /// The user's `session.toml`, or the error [`Session::save`] reports
    /// when there is no configuration directory.
    fn user_file() -> Result<std::path::PathBuf, confy::ConfyError> {
        vix_fileops::user_dirs::config_file(APP_NAME, SESSION_NAME).ok_or_else(|| {
            confy::ConfyError::BadConfigDirectory("no configuration directory".to_string())
        })
    }

    /// Persist sessions to an explicit file (the counterpart of
    /// [`Session::load_from`]); parent directories are created as needed.
    /// Narrowed to owner-only on Unix, same as [`Session::save`].
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written or
    /// serialized.
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), confy::ConfyError> {
        // The extra keys (T826, T936, T941) are kept from the file being
        // replaced.
        let extras = Extras::read(path);
        let stored = Stored {
            last_seen_version: extras.last_seen_version,
            session: self,
            bookmarks: extras.bookmarks,
            changelists: extras.changelists,
            grid_widths: extras.grid_widths,
        };
        confy::store_path(path, stored)?;
        vix_fileops::restrict_to_owner(path);
        Ok(())
    }

    /// The version whose release notes were last seen, from the user's
    /// `session.toml` ([`LAST_SEEN_VERSION_KEY`]); `None` when the file or
    /// the key is missing. Never creates the file.
    #[must_use]
    pub fn last_seen_version() -> Option<String> {
        Self::user_file()
            .ok()
            .and_then(|path| Self::last_seen_version_from(&path))
    }

    /// [`Session::last_seen_version`] for an explicit file.
    #[must_use]
    pub fn last_seen_version_from(path: &std::path::Path) -> Option<String> {
        Extras::read(path).last_seen_version
    }

    /// Record `version` as the last one whose release notes were seen, in
    /// the user's `session.toml`, leaving the saved sessions as they are.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_seen_version(version: &str) -> Result<(), confy::ConfyError> {
        Self::record_seen_version_to(&Self::user_file()?, version)
    }

    /// [`Session::record_seen_version`] for an explicit file; the file is
    /// created when missing and narrowed to owner-only on Unix.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_seen_version_to(
        path: &std::path::Path,
        version: &str,
    ) -> Result<(), confy::ConfyError> {
        let session = Self::load_existing_from(path);
        let extras = Extras::read(path);
        let stored = Stored {
            last_seen_version: Some(version.to_string()),
            session: &session,
            bookmarks: extras.bookmarks,
            changelists: extras.changelists,
            grid_widths: extras.grid_widths,
        };
        confy::store_path(path, stored)?;
        vix_fileops::restrict_to_owner(path);
        Ok(())
    }

    /// The bookmarks saved for the workspace `root` in the user's
    /// `session.toml` ([`BOOKMARKS_KEY`], T936), in the order they were
    /// saved; none when the file or the key is missing. Never creates the
    /// file.
    #[must_use]
    pub fn bookmarks(root: &str) -> Vec<BookmarkRecord> {
        Self::user_file()
            .ok()
            .map_or_default(|path| Self::bookmarks_from(&path, root))
    }

    /// [`Session::bookmarks`] for an explicit file.
    #[must_use]
    pub fn bookmarks_from(path: &std::path::Path, root: &str) -> Vec<BookmarkRecord> {
        Extras::read(path)
            .bookmarks
            .into_iter()
            .filter(|b| b.root == root)
            .map(|b| BookmarkRecord::new(b.path, b.line, b.col, b.mnemonic))
            .collect()
    }

    /// Replace the bookmarks saved for the workspace `root` in the user's
    /// `session.toml` with `marks`, leaving the saved sessions and every
    /// other workspace's bookmarks as they are (T936).
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_bookmarks(root: &str, marks: &[BookmarkRecord]) -> Result<(), confy::ConfyError> {
        Self::record_bookmarks_to(&Self::user_file()?, root, marks)
    }

    /// [`Session::record_bookmarks`] for an explicit file; the file is
    /// created when missing and narrowed to owner-only on Unix. Bookmarks of
    /// a workspace the file no longer keeps a session for (one dropped past
    /// the most recent 50) are dropped too, so the file does not grow
    /// without bound; `root`'s own are always kept.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_bookmarks_to(
        path: &std::path::Path,
        root: &str,
        marks: &[BookmarkRecord],
    ) -> Result<(), confy::ConfyError> {
        let session = Self::load_existing_from(path);
        let extras = Extras::read(path);
        let mut bookmarks: Vec<StoredBookmark> = extras
            .bookmarks
            .into_iter()
            .filter(|b| b.root != root && session.workspace(&b.root).is_some())
            .collect();
        bookmarks.extend(marks.iter().map(|m| StoredBookmark {
            root: root.to_string(),
            path: m.path.clone(),
            line: m.line,
            col: m.col,
            mnemonic: m.mnemonic,
        }));
        let stored = Stored {
            last_seen_version: extras.last_seen_version,
            session: &session,
            bookmarks,
            changelists: extras.changelists,
            grid_widths: extras.grid_widths,
        };
        confy::store_path(path, stored)?;
        vix_fileops::restrict_to_owner(path);
        Ok(())
    }

    /// The changelists saved for the workspace `root` in the user's
    /// `session.toml` ([`CHANGELISTS_KEY`], T941), in the order they were
    /// saved; none when the file or the key is missing. Never creates the
    /// file.
    #[must_use]
    pub fn changelists(root: &str) -> Vec<ChangelistRecord> {
        Self::user_file()
            .ok()
            .map_or_default(|path| Self::changelists_from(&path, root))
    }

    /// [`Session::changelists`] for an explicit file.
    #[must_use]
    pub fn changelists_from(path: &std::path::Path, root: &str) -> Vec<ChangelistRecord> {
        Extras::read(path)
            .changelists
            .into_iter()
            .filter(|c| c.root == root)
            .map(|c| ChangelistRecord::new(c.name, c.files, c.shelved))
            .collect()
    }

    /// Replace the changelists saved for the workspace `root` in the user's
    /// `session.toml` with `lists`, leaving the saved sessions, the
    /// bookmarks and every other workspace's changelists as they are (T941).
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_changelists(
        root: &str,
        lists: &[ChangelistRecord],
    ) -> Result<(), confy::ConfyError> {
        Self::record_changelists_to(&Self::user_file()?, root, lists)
    }

    /// [`Session::record_changelists`] for an explicit file; the file is
    /// created when missing and narrowed to owner-only on Unix. As with
    /// bookmarks, the changelists of a workspace the file no longer keeps a
    /// session for are dropped; `root`'s own are always kept. A list with
    /// no files and nothing shelved is kept only when it has a name, so an
    /// empty default list writes nothing.
    ///
    /// # Errors
    /// Returns a [`confy::ConfyError`] if the file cannot be written.
    pub fn record_changelists_to(
        path: &std::path::Path,
        root: &str,
        lists: &[ChangelistRecord],
    ) -> Result<(), confy::ConfyError> {
        let session = Self::load_existing_from(path);
        let extras = Extras::read(path);
        let mut changelists: Vec<StoredChangelist> = extras
            .changelists
            .into_iter()
            .filter(|c| c.root != root && session.workspace(&c.root).is_some())
            .collect();
        changelists.extend(
            lists
                .iter()
                .filter(|l| !l.name.is_empty() || !l.files.is_empty() || !l.shelved.is_empty())
                .map(|l| StoredChangelist {
                    root: root.to_string(),
                    name: l.name.clone(),
                    files: l.files.clone(),
                    shelved: l.shelved.clone(),
                }),
        );
        let stored = Stored {
            last_seen_version: extras.last_seen_version,
            session: &session,
            bookmarks: extras.bookmarks,
            changelists,
            grid_widths: extras.grid_widths,
        };
        confy::store_path(path, stored)?;
        vix_fileops::restrict_to_owner(path);
        Ok(())
    }

    /// The saved session for `root`, if any.
    #[must_use]
    pub fn workspace(&self, root: &str) -> Option<&WorkspaceSession> {
        self.workspaces.iter().find(|w| w.root == root)
    }

    /// Record `root`'s script-trust decision (T132) — `None` for "not yet
    /// asked", `Some(true)`/`Some(false)` for trusted/declined — creating a
    /// minimal entry if `root` has no saved session yet (the trust prompt
    /// can fire before the first real `set_workspace` save, e.g. a brand
    /// new workspace opened with a file argument). Deliberately **not**
    /// [`Self::set_workspace`]: that also bumps `visits` (this isn't an
    /// "open" event) and this narrow field-set shouldn't disturb anything
    /// else already saved for `root` (open files, project history, …).
    pub fn set_scripts_trusted(&mut self, root: &str, trusted: Option<bool>) {
        if let Some(ws) = self.workspaces.iter_mut().find(|w| w.root == root) {
            ws.scripts_trusted = trusted;
        } else {
            self.workspaces.insert(
                0,
                WorkspaceSession {
                    root: root.to_string(),
                    scripts_trusted: trusted,
                    ..Default::default()
                },
            );
            self.workspaces.truncate(MAX_WORKSPACES);
        }
    }

    /// Record a remote workspace's trust decision (T714): `None` for "not
    /// yet asked", `Some(true)`/`Some(false)` for trusted/declined. Like
    /// [`Self::set_scripts_trusted`], it creates a minimal entry for a root
    /// with no saved session yet and leaves everything else alone.
    pub fn set_remote_trusted(&mut self, root: &str, trusted: Option<bool>) {
        if let Some(ws) = self.workspaces.iter_mut().find(|w| w.root == root) {
            ws.remote_trusted = trusted;
        } else {
            self.workspaces.insert(
                0,
                WorkspaceSession {
                    root: root.to_string(),
                    remote_trusted: trusted,
                    ..Default::default()
                },
            );
            self.workspaces.truncate(MAX_WORKSPACES);
        }
    }

    /// Record the Jupyter evaluation trust decision for `root` (T734f).
    /// Like [`Self::set_scripts_trusted`], it creates a minimal entry for a
    /// root with no saved session yet and leaves everything else alone.
    pub fn set_jupyter_trusted(&mut self, root: &str, trusted: Option<bool>) {
        if let Some(ws) = self.workspaces.iter_mut().find(|w| w.root == root) {
            ws.jupyter_trusted = trusted;
        } else {
            self.workspaces.insert(
                0,
                WorkspaceSession {
                    root: root.to_string(),
                    jupyter_trusted: trusted,
                    ..Default::default()
                },
            );
            self.workspaces.truncate(MAX_WORKSPACES);
        }
    }

    /// Record the last ACP agent `command` and its `session` id for `root`
    /// (T635). Like [`Self::set_scripts_trusted`], it creates a minimal entry
    /// for a root with no saved session yet and leaves everything else alone.
    pub fn set_acp_session(&mut self, root: &str, command: &str, session: &str) {
        let (command, session) = (Some(command.to_string()), Some(session.to_string()));
        if let Some(ws) = self.workspaces.iter_mut().find(|w| w.root == root) {
            ws.acp_agent = command;
            ws.acp_session = session;
        } else {
            self.workspaces.insert(
                0,
                WorkspaceSession {
                    root: root.to_string(),
                    acp_agent: command,
                    acp_session: session,
                    ..Default::default()
                },
            );
            self.workspaces.truncate(MAX_WORKSPACES);
        }
    }

    /// Put `name` (a canonical `ssh://` name) at the front of
    /// [`Session::recent_remotes`], dropping an older copy and anything past
    /// [`MAX_RECENT_REMOTES`].
    pub fn push_recent_remote(&mut self, name: &str) {
        self.recent_remotes.retain(|r| r != name);
        self.recent_remotes.insert(0, name.to_string());
        self.recent_remotes.truncate(MAX_RECENT_REMOTES);
    }

    /// Insert or replace the session for its root, moving it to the front and
    /// capping the total number of retained workspaces.
    ///
    /// The trust decisions (`scripts_trusted`, `remote_trusted`,
    /// `jupyter_trusted`) are not part
    /// of a captured session, so a `ws` that leaves one unset keeps the
    /// prior entry's answer rather than forgetting it.
    pub fn set_workspace(&mut self, mut ws: WorkspaceSession) {
        // Carry the prior visit count forward, incremented — set_workspace is
        // called once per open/save, so this counts opens for frecency ranking.
        // `last_visit` is stamped by the caller via `record_visit` before saving.
        let prior = self
            .workspaces
            .iter()
            .find(|w| w.root == ws.root)
            .map_or(0, |w| w.visits);
        // SES-F1: a visit count at the top of `u32` stays there.
        ws.visits = prior.checked_add(1).unwrap_or(prior).max(ws.visits);
        if let Some(old) = self.workspaces.iter().find(|w| w.root == ws.root) {
            ws.scripts_trusted = ws.scripts_trusted.or(old.scripts_trusted);
            ws.remote_trusted = ws.remote_trusted.or(old.remote_trusted);
            ws.jupyter_trusted = ws.jupyter_trusted.or(old.jupyter_trusted);
            if ws.acp_session.is_none() {
                ws.acp_agent.clone_from(&old.acp_agent);
                ws.acp_session.clone_from(&old.acp_session);
            }
        }
        self.workspaces.retain(|w| w.root != ws.root);
        self.workspaces.insert(0, ws);
        self.workspaces.truncate(MAX_WORKSPACES);
    }

    /// Workspace roots ranked by *frecency* (frequency × recency) relative to
    /// `now` (unix seconds), most relevant first. Recent opens outweigh old ones:
    /// a visit within a day counts most, then a week, then older.
    #[must_use]
    pub fn frecency_ordered(&self, now: i64) -> Vec<String> {
        // A workspace whose age cannot be computed (a stored `last_visit` too far
        // from `now` for `i64`) is unknown, not old: it has no score and ranks
        // after every workspace that does (SES-F2).
        let score = |w: &WorkspaceSession| -> Option<i64> {
            let age = now.checked_sub(w.last_visit)?;
            let weight = if w.last_visit == 0 {
                1
            } else if age < 86_400 {
                8
            } else if age < 604_800 {
                4
            } else if age < 2_592_000 {
                2
            } else {
                1
            };
            #[expect(
                clippy::arithmetic_side_effects,
                reason = "RCA-EXC-2: visits is a u32 and the weight is at most 8, so the product is below 2^36"
            )]
            let score = i64::from(w.visits) * weight;
            Some(score)
        };
        let mut ranked: Vec<&WorkspaceSession> = self.workspaces.iter().collect();
        // `None` sorts below every `Some`, so `Reverse` puts unknown scores last.
        ranked.sort_by_key(|w| std::cmp::Reverse(score(w)));
        ranked.into_iter().map(|w| w.root.clone()).collect()
    }
}

#[cfg(test)]
mod tests;
