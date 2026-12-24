//! The text a buffer is compared with (T1082): a stored version of its file as
//! a checkout would write it, decoded as the file opener decodes it. The
//! change gutter, the hunk actions, the diffs against HEAD and the index, and
//! the merge editor all read it here.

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

use std::path::Path;

use super::App;
use super::git::git_error_text;
use crate::editor::Tab;
use crate::encoding::{self, TextEncoding};
use crate::git::{BlobAt, CheckedOut, FilterBlock, Filters};

/// A stored version of a file as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BaseText {
    /// The text, without a byte-order mark.
    pub(super) text: String,
    /// The encoding the text came from and goes back to the index in, or
    /// `None` when its bytes are not text in any: then `text` is only good
    /// for looking at.
    pub(super) encoding: Option<TextEncoding>,
}

/// The file has a Git filter that gave no text: there is nothing to compare
/// with and nothing safe to stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Blocked {
    filter: String,
    why: FilterBlock,
}

/// A stored version of a file, or why there is none. A version that does not
/// have the file is the empty text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum GitBase {
    /// The text to compare with.
    Text(BaseText),
    /// A filter is in the way.
    Blocked(Blocked),
}

impl GitBase {
    /// UTF-8 `text` as a base.
    pub(super) fn utf8(text: impl Into<String>) -> Self {
        Self::Text(BaseText {
            text: text.into(),
            encoding: Some(TextEncoding::UTF8),
        })
    }
}

impl BaseText {
    /// Decode `bytes`: as `buffer`'s encoding when that is exact (it may have
    /// been picked by hand), else as the file opener would.
    fn decode(bytes: &[u8], buffer: Option<TextEncoding>) -> Self {
        let exact = buffer
            .and_then(|enc| encoding::decode_exact(bytes, enc).map(|text| (text, enc)))
            .or_else(|| encoding::detect(bytes));
        match exact {
            Some((text, enc)) => Self {
                text,
                encoding: Some(enc),
            },
            None => Self {
                text: encoding::decode_lossy(bytes, buffer.unwrap_or(TextEncoding::UTF8)).0,
                encoding: None,
            },
        }
    }
}

/// Whether `checked_out` ends every line with CRLF and `buffer` none, so the
/// difference may be git's line-end conversion rather than a change.
fn only_line_ends_may_differ(checked_out: &str, buffer: &str) -> bool {
    let crlf = checked_out.matches("\r\n").count();
    crlf > 0
        && crlf == checked_out.matches('\n').count()
        && buffer.contains('\n')
        && !buffer.contains('\r')
}

impl App {
    /// Whether the git runs Vix makes by itself may start the programs Git's
    /// configuration names (T1087): only in a trusted workspace, since a copied
    /// repository brings its configuration along.
    pub(super) fn git_filters(&self) -> Filters {
        if self.workspace_trusted() {
            Filters::Run
        } else {
            Filters::Refuse
        }
    }

    /// The version `at` of root-relative `rel`, to compare with `buffer` (its
    /// encoding and text, when it is open). `None` when that version does not
    /// have the file.
    ///
    /// The file's filter runs only in a trusted workspace ([`App::git_filters`]).
    pub(super) fn checked_out_text(
        &self,
        rel: &str,
        at: BlobAt<'_>,
        buffer: Option<(TextEncoding, &str)>,
    ) -> Result<Option<BaseText>, Blocked> {
        let bytes = match crate::git::checked_out_blob(&self.root, rel, at, self.git_filters()) {
            CheckedOut::Bytes(bytes) => bytes,
            CheckedOut::Blocked { filter, why } => return Err(Blocked { filter, why }),
            _ => return Ok(None),
        };
        let mut base = BaseText::decode(&bytes, buffer.map(|(enc, _)| enc));
        // With `core.autocrlf=true` a checkout writes CRLF, but a working file
        // an editor wrote with LF is no change to git, so it is none here.
        if buffer.is_some_and(|(_, text)| only_line_ends_may_differ(&base.text, text))
            && crate::git::stored_without_crlf(&self.root, rel, at)
        {
            base.text = base.text.replace("\r\n", "\n");
        }
        Ok(Some(base))
    }

    /// [`App::checked_out_text`] of the open file `path`, as the gutter and
    /// the hunk actions cache it: a file outside the workspace, or absent from
    /// that version, compares with nothing.
    pub(super) fn base_of_tab(&self, path: &Path, at: BlobAt<'_>) -> GitBase {
        let Some(rel) = self
            .path_under_root(path)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
        else {
            return GitBase::utf8("");
        };
        let tab = self
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(path));
        let text = tab.map(Tab::text);
        let buffer = tab.map(|t| t.encoding).zip(text.as_deref());
        match self.checked_out_text(&rel, at, buffer) {
            Ok(Some(base)) => GitBase::Text(base),
            Ok(None) => GitBase::utf8(""),
            Err(blocked) => GitBase::Blocked(blocked),
        }
    }

    /// The file at `path` as the workspace holds it now, read through the
    /// authority and decoded as its buffer is (T1081). A file that is gone, or
    /// too large to open, is empty.
    pub(super) fn base_on_disk(&self, path: &Path) -> GitBase {
        let buffer = self
            .editor
            .tabs
            .iter()
            .find(|t| t.path.as_deref() == Some(path))
            .map(|t| t.encoding);
        crate::authority::current()
            .read_limited(path, vix_fileops::HARD_MAX_TEXT_BYTES)
            .map_or_else(
                |_| GitBase::utf8(""),
                |bytes| GitBase::Text(BaseText::decode(&bytes, buffer)),
            )
    }

    /// Say why a file has nothing to compare with. When trusting the
    /// workspace would help, ask: the user just asked for something that runs
    /// the filter, even if they said no to something else before. A remote
    /// workspace is trusted in its own way (T714), so it is only told.
    pub(super) fn report_blocked(&mut self, blocked: &Blocked) {
        let filter = blocked.filter.as_str();
        self.status = match blocked.why {
            FilterBlock::NotAllowed => t!("status.git_filter_untrusted", filter = filter),
            FilterBlock::NotDownloaded => t!("status.git_filter_not_downloaded"),
            _ => t!("status.git_filter_failed", filter = filter),
        }
        .to_string();
        if blocked.why == FilterBlock::NotAllowed
            && self.remote_host().is_none()
            && self.script_trust.is_none()
        {
            self.script_trust = Some(self.trust_prompt(None, Some(filter.to_string())));
            self.script_trust_opened_at = Some(std::time::Instant::now());
        }
    }

    /// `base` to splice a hunk into, or `Err`, with the status line saying why,
    /// when its bytes are not text that goes back unchanged.
    pub(super) fn stageable(&mut self, base: BaseText) -> Result<(String, TextEncoding), ()> {
        let Some(encoding) = base.encoding else {
            self.status = t!("status.git_base_not_text").to_string();
            return Err(());
        };
        Ok((base.text, encoding))
    }

    /// The staged version of `rel` to splice a hunk into, or `None` when the
    /// index does not have it. `Err`, with the status line saying why, when it
    /// can't be read as text that goes back unchanged (T1082).
    pub(super) fn staged_base(&mut self, rel: &str) -> Result<Option<(String, TextEncoding)>, ()> {
        let text = self.editor.active_tab().map_or_default(Tab::text);
        let buffer = self
            .editor
            .active_tab()
            .map(|t| (t.encoding, text.as_str()));
        match self.checked_out_text(rel, crate::git::BlobAt::Index, buffer) {
            Ok(None) => Ok(None),
            Ok(Some(base)) => self.stageable(base).map(Some),
            Err(blocked) => {
                self.report_blocked(&blocked);
                Err(())
            }
        }
    }

    /// Write `new_index`, in `encoding`, as `rel`'s index content, reporting
    /// success via `ok_key` or failure via `err_key` (with git's own error).
    /// Extracted after this tail was found duplicated in
    /// `stage_hunk`/`unstage_hunk` (Run H, T528).
    pub(super) fn apply_hunk_index(
        &mut self,
        rel: &str,
        (new_index, encoding): (&str, TextEncoding),
        ok_key: &str,
        err_key: &str,
    ) {
        let bytes = match crate::encoding::encode(new_index, encoding) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.status = t!(
                    "status.git_hunk_unmappable",
                    encoding = e.encoding,
                    ch = e.ch
                )
                .to_string();
                return;
            }
        };
        match crate::git::stage_bytes(&self.root, rel, &bytes) {
            Ok(()) => {
                self.refresh_git();
                self.status = t!(ok_key).to_string();
            }
            Err(e) => self.status = t!(err_key, error = git_error_text(&e)).to_string(),
        }
    }

    /// Forget every cached base text, so the next gutter or hunk action reads
    /// it again: HEAD or the index may have moved, or the workspace is now
    /// trusted to run a filter.
    pub(super) fn forget_git_bases(&mut self) {
        self.git_head_cache.clear();
        self.git_gutter_base_cache.clear();
        self.git_gutter_cache_key = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_is_decoded_as_the_buffer_was() {
        let latin = TextEncoding::from_label("windows-1252").unwrap();
        let base = BaseText::decode(b"caf\xE9\n", Some(latin));
        assert_eq!(base.text, "caf\u{e9}\n");
        assert_eq!(base.encoding, Some(latin));
        // A BOM is part of the encoding, not of the first line.
        let base = BaseText::decode(b"\xEF\xBB\xBFone\n", TextEncoding::from_label("UTF-8 BOM"));
        assert_eq!(base.text, "one\n");
        // The buffer's encoding does not fit: decode as the opener would.
        let base = BaseText::decode(b"\xFF\xFEo\0\n\0", Some(TextEncoding::UTF8));
        assert_eq!(base.text, "o\n");
        assert_eq!(base.encoding.unwrap().to_string(), "UTF-16LE BOM");
        // Not text in any encoding: to look at only.
        let base = BaseText::decode(b"\xFF\xFEo\0\n", Some(TextEncoding::UTF8));
        assert_eq!(base.encoding, None);
    }

    #[test]
    fn line_ends_alone_are_told_from_other_changes() {
        assert!(only_line_ends_may_differ("a\r\nb\r\n", "a\nX\n"));
        assert!(!only_line_ends_may_differ("a\r\nb\n", "a\nb\n"), "mixed");
        assert!(!only_line_ends_may_differ("a\nb\n", "a\nb\n"));
        assert!(!only_line_ends_may_differ("a\r\n", "a\r\n"));
        assert!(!only_line_ends_may_differ("a\r\n", "a"), "no line end");
    }
}
