//! What a [`super::Confirm`] does when answered (moved out of `app.rs`,
//! T1013, so the file has room for the Emacs-lock question).

/// What a [`super::Confirm`] does when answered yes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ConfirmKind {
    /// Delete [`super::Confirm::paths`] (explorer Delete).
    #[default]
    Delete,
    /// `git add -A`, then open the commit prompt (T577).
    StageAllAndCommit,
    /// Open [`super::Confirm::paths`] (one file) although it is above `large_file_mb` (T571).
    OpenLarge,
    /// Open [`super::Confirm::paths`] (one file) in the byte editor: it is binary (T571).
    OpenBinary,
    /// Open [`super::Confirm::paths`] (one file) in the Large File Viewer. Since T830
    /// a file past the 1 GiB ceiling opens there without asking, so Vix no
    /// longer raises this prompt; the variant stays (and still works if raised)
    /// so the published enum keeps its variants and order.
    OpenLargeViewer,
    /// Discard the unstaged changes to [`super::Confirm::paths`] (one root-relative
    /// file) from the Git panel (T657).
    GitDiscard,
    /// Share the integrated terminal with the Cowork session's guests
    /// (T697); the message warns that everything it shows is visible.
    CoworkShareTerminal,
    /// Let Cowork guests with terminal permission type in the shared
    /// terminal (T697).
    CoworkTerminalInput,
    /// A save found [`super::Confirm::paths`] (one file) changed on disk since the
    /// buffer last read or wrote it (T713): overwrite, compare, or cancel.
    SaveConflict,
    /// Trust the open remote workspace to run its own code (T714).
    TrustRemote,
    /// Build and start the workspace's dev container with the
    /// `devcontainer` CLI, then open it (T718). [`super::Confirm::paths`] holds the
    /// `devcontainer.json`.
    DevcontainerUp,
    /// Run an Org source block in a Jupyter kernel although the workspace
    /// is not trusted (T734c/d, `spec/jupyter`).
    JupyterRunBlock,
    /// Offer back a hot-exit backup of unsaved text (T629): recover, show
    /// the diff, discard, or decide later.
    RecoverBackup,
    /// Drop a stash (T634); [`super::Confirm::paths`] holds its `stash@{N}`.
    GitStashDrop,
    /// Remove a linked worktree (T634); [`super::Confirm::paths`] holds its path.
    GitWorktreeRemove,
    /// Undo one hunk of the open review in the working tree (T665);
    /// [`super::Confirm::paths`] holds its file.
    GitReviewDiscard,
    /// Undo every text hunk of the open review in the working tree (T665);
    /// the confirmation names how many hunks and files.
    GitReviewDiscardAll,
    /// Undo only the selected changed lines of a review hunk in the working
    /// tree (T665); [`super::Confirm::paths`] holds the file.
    GitReviewDiscardLines,
    /// Open a prefilled GitHub issue for the crash report in
    /// [`super::Confirm::paths`] in the browser (`spec/crash-reports`).
    ReportCrash,
    /// Send an HTTP request that uses secret variables (`$processEnv`,
    /// `$dotenv`, `$aadToken`) after showing it masked (T848);
    /// [`super::Confirm::paths`] holds the `.http` file, when it has one.
    HttpSendSecrets,
    /// Send a FHIR write (create, update, delete) after showing its
    /// operation, destination and any `If-Match` version (T807).
    FhirWrite,
    /// Save [`super::Confirm::paths`] (one file) although an Emacs lock
    /// (`.#name`) beside it says Emacs is editing it (T1013).
    EmacsLock,
}
