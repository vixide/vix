//! Org → Capture: the template wizard (one prompt per `%^{}` field, then
//! tags), the review buffer, and filing the entry at its target. The template
//! logic itself is in `vix-org-capture`.

use crate::app::chooser::ChooserSlot;
use crate::geo::Geo;

use super::super::{App, CaptureChooser, PendingCapture, Prompt, PromptKind};

impl App {
    /// Start capturing with the `org_capture_templates` entry whose `key`
    /// matches (the fixed **Capture → Anything…/Task…/Babel…/Note…/Contact…**
    /// menu items resolve to the built-in `"a"`/`"t"`/`"b"`/`"n"`/`"c"`
    /// templates this way). Reports a status message instead if no such template is configured.
    pub(crate) fn start_capture_by_key(&mut self, key: &str) {
        let Some(template) = self
            .settings
            .org_capture_templates
            .iter()
            .find(|t| t.key == key)
            .cloned()
        else {
            self.status = t!("status.org_capture_missing_key", key = key).to_string();
            return;
        };
        self.start_capture(template);
    }

    /// Open the Org-capture chooser (**Capture → Choose Template…**): every
    /// configured template, selectable by arrow keys/click.
    pub(super) fn open_capture_chooser(&mut self) {
        if self.settings.org_capture_templates.is_empty() {
            self.status = t!("status.org_capture_no_templates").to_string();
            return;
        }
        self.chooser.open_capture(CaptureChooser { selected: 0 });
    }

    /// Begin capturing with `template`: queue its `%^{}` field prompts (and a
    /// tag prompt, if it uses `%^g`/`%^G`), then open the first one.
    pub(super) fn start_capture(&mut self, template: vix_org_capture::CaptureTemplate) {
        let prompts = vix_org_capture::extract_prompts(&template.template);
        let wants_tags = vix_org_capture::wants_tags(&template.template);
        self.pending_capture = Some(PendingCapture {
            template,
            prompts,
            answers: Vec::new(),
            next: 0,
            wants_tags,
            tags: None,
        });
        self.advance_capture();
    }

    /// Open the next unanswered prompt in the active capture wizard, or
    /// finish the capture once every field (and the tag prompt, if any) has
    /// been answered. Each prompt carries a live preview of the template in
    /// progress (see [`App::capture_preview`]).
    pub(super) fn advance_capture(&mut self) {
        let Some(pc) = self.pending_capture.as_ref() else {
            return;
        };
        let next_idx = pc.next;
        let field = pc.prompts.get(next_idx).cloned();
        let show_tags_prompt = field.is_none() && pc.wants_tags && pc.tags.is_none();
        if let Some(field) = field {
            let mut prompt = Prompt::new(PromptKind::OrgCaptureField, field.label.clone())
                .with_input(field.default);
            if let Some(preview) = self.capture_preview(Some(next_idx), false) {
                prompt = prompt.with_preview(preview);
            }
            self.prompt = Some(prompt);
        } else if show_tags_prompt {
            let mut prompt = Prompt::new(
                PromptKind::OrgCaptureField,
                t!("prompt.org_capture_tags").to_string(),
            );
            if let Some(preview) = self.capture_preview(None, true) {
                prompt = prompt.with_preview(preview);
            }
            self.prompt = Some(prompt);
        } else {
            self.finish_capture();
        }
    }

    /// A live preview of the active capture's template: answered fields
    /// substituted, the field at `current` (if any) marked `‹Label›`
    /// (`tags_current` does the same for the trailing tag prompt), every
    /// other placeholder (`%t`, `%a`, …) expanded immediately from
    /// [`App::capture_context`]. `None` if no capture is in progress.
    fn capture_preview(&mut self, current: Option<usize>, tags_current: bool) -> Option<String> {
        let pc = self.pending_capture.as_ref()?;
        let template = pc.template.template.clone();
        let prompts = pc.prompts.clone();
        let answers = pc.answers.clone();
        let tags = pc.tags.clone();
        let ctx = self.capture_context();
        let tags = tags.as_deref().map(Self::format_capture_tags);
        Some(vix_org_capture::preview(
            &template,
            &prompts,
            &answers,
            current,
            tags.as_deref(),
            tags_current,
            &ctx,
        ))
    }

    /// Accept one answer in the active capture wizard: a `%^{}` field until
    /// they're exhausted, then (if the template wants tags) the tag prompt.
    pub(super) fn accept_capture_field(&mut self, input: &str) {
        let Some(pc) = self.pending_capture.as_mut() else {
            return;
        };
        if pc.next < pc.prompts.len() {
            pc.answers.push(input.to_string());
            pc.next = pc.next.plus(1);
        } else {
            pc.tags = Some(input.to_string());
        }
        self.advance_capture();
    }

    /// Expand and wrap the active capture's template. Files it immediately
    /// when the template sets `immediate_finish`; otherwise opens a final
    /// review buffer (multiline, Alt+Enter = newline) the user can edit before filing.
    pub(super) fn finish_capture(&mut self) {
        let Some(pc) = self.pending_capture.take() else {
            return;
        };
        let ctx = self.capture_context();
        let tags = pc.tags.as_deref().map(Self::format_capture_tags);
        let expansion =
            vix_org_capture::expand(&pc.template.template, &pc.answers, tags.as_deref(), &ctx);
        let wrapped = vix_org_capture::wrap_entry(pc.template.entry_type, &expansion.text);
        if pc.template.immediate_finish {
            self.file_capture(&pc.template, &wrapped);
        } else {
            self.open_capture_review(pc.template, wrapped);
        }
    }

    /// Open the review buffer holding `text`, which files by `template`.
    fn open_capture_review(&mut self, template: vix_org_capture::CaptureTemplate, text: String) {
        let title = t!(
            "prompt.org_capture_review",
            description = template.description
        );
        self.prompt =
            Some(Prompt::new(PromptKind::OrgCaptureReview, title.to_string()).with_input(text));
        self.capture_review = Some(template);
    }

    /// Accept the (possibly hand-edited) review buffer and file it.
    pub(super) fn accept_capture_review(&mut self, input: &str) {
        if let Some(template) = self.capture_review.take() {
            self.file_capture(&template, input);
        }
    }

    /// Turn raw whitespace-separated tag text (`"work urgent"`) into Org's
    /// trailing tag syntax (`":work:urgent:"`); empty input yields no tags.
    pub(super) fn format_capture_tags(raw: &str) -> String {
        let tags: Vec<&str> = raw.split_whitespace().collect();
        if tags.is_empty() {
            String::new()
        } else {
            format!(":{}:", tags.join(":"))
        }
    }

    /// Build the placeholder-expansion [`vix_org_capture::Context`] from the
    /// current date/time, active buffer, selection, and clipboard.
    fn capture_context(&mut self) -> vix_org_capture::Context {
        let now = jiff::ZonedDateTime::now();
        let path = self.active_path();
        let line = self
            .editor
            .active_tab()
            .map_or(0, |t| t.editor.cursor_line());
        let annotation = path.as_ref().map_or_else(String::new, |p| {
            let rel = self.root_relative(p);
            format!("[[file:{rel}::{}][{rel}:{}]]", line.plus(1), line.plus(1))
        });
        let initial = self
            .editor
            .active_tab_mut()
            .and_then(|t| t.editor.get_selection_text())
            .unwrap_or_default();
        let file_name = path
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_default(|n| n.to_string_lossy().into_owned());
        let file_path = path.map_or_default(|p| p.to_string_lossy().into_owned());
        let clipboard = vix_clipboard::get().unwrap_or_default();
        vix_org_capture::Context {
            year: i32::from(now.year()),
            month: u32::from(now.month().unsigned_abs()),
            day: u32::from(now.day().unsigned_abs()),
            hour: u32::from(now.hour().unsigned_abs()),
            minute: u32::from(now.minute().unsigned_abs()),
            weekday: now.strftime("%a").to_string(),
            annotation,
            initial,
            file_name,
            file_path,
            clipboard,
        }
    }

    /// File `wrapped` (already expanded and entry-wrapped) per `template`'s
    /// target, prepend/empty-lines/clock-in properties. When that fails (the
    /// message says why), the text comes back in the review buffer, so it is
    /// never lost (T1095).
    fn file_capture(&mut self, template: &vix_org_capture::CaptureTemplate, text: &str) {
        let wrapped = if template.clock_in {
            Self::insert_capture_clock(text, &crate::org::clock_in(&Self::org_timestamp()))
        } else {
            text.to_string()
        };
        let prepend = template.prepend;
        let empty_lines = template.empty_lines;
        let filed = match vix_org_capture::Target::parse(&template.target) {
            vix_org_capture::Target::Cursor => {
                let (entry, area) = (format!("{wrapped}\n"), self.layout.editor);
                // No tab, an image or a read-only buffer takes no text: the
                // entry goes into a new buffer (T1095).
                self.editor.insert_str(&entry, area) || {
                    self.run_action("file.new");
                    self.editor.insert_str(&entry, area)
                }
            }
            vix_org_capture::Target::File(rel) => self.file_capture_write(&rel, |content| {
                vix_org_capture::insert_top_level(content, &wrapped, prepend, empty_lines)
            }),
            vix_org_capture::Target::FileHeadline(rel, headline) => {
                self.file_capture_write(&rel, |content| {
                    vix_org_capture::insert_under_headline(
                        content,
                        &headline,
                        &wrapped,
                        prepend,
                        empty_lines,
                    )
                })
            }
            vix_org_capture::Target::FileDatetree(rel) => {
                let ctx = self.capture_context();
                self.file_capture_write(&rel, |content| {
                    vix_org_capture::insert_datetree(content, &ctx, &wrapped, prepend, empty_lines)
                })
            }
            vix_org_capture::Target::Id(id) => {
                self.file_capture_by_id(&id, &wrapped, prepend, empty_lines)
            }
        };
        if filed {
            self.status = t!(
                "status.org_captured",
                description = template.description.clone()
            )
            .to_string();
        } else {
            self.open_capture_review(template.clone(), text.to_string());
        }
    }

    /// Read the project file at `rel` (relative to the workspace root, empty
    /// content if it doesn't exist yet), run `build` over its content, then
    /// write the result back and open it. `false`, with an error message, when
    /// it could not be read (it is then left as it is) or written.
    fn file_capture_write(&mut self, rel: &str, build: impl FnOnce(&str) -> String) -> bool {
        let path = self.root.join(rel);
        match self.org_read(&path) {
            Ok(old) => {
                let new = build(old.as_deref().unwrap_or_default());
                self.org_replace_and_open(&path, old.as_deref(), &new)
            }
            Err(e) => {
                self.messages
                    .error(t!("msg.save_failed", error = e).to_string());
                false
            }
        }
    }

    /// File `wrapped` under the headline/node carrying `:ID: id`, searching
    /// every project `.org` file. Reports and returns `false` if no such id is
    /// found or the file cannot be written.
    fn file_capture_by_id(
        &mut self,
        id: &str,
        wrapped: &str,
        prepend: bool,
        empty_lines: u8,
    ) -> bool {
        for path in self.file_index.clone() {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("org"))
                && let Ok(Some(content)) = self.org_read(&path)
                && let Some(new) =
                    vix_org_capture::insert_under_id(&content, id, wrapped, prepend, empty_lines)
            {
                return self.org_replace_and_open(&path, Some(&content), &new);
            }
        }
        self.status = t!("status.org_capture_id_not_found", id = id).to_string();
        false
    }

    /// Splice a `CLOCK:` line right after `wrapped`'s first (headline) line.
    pub(super) fn insert_capture_clock(wrapped: &str, clock_line: &str) -> String {
        match wrapped.split_once('\n') {
            Some((first, rest)) => format!("{first}\n  {clock_line}\n{rest}"),
            None => format!("{wrapped}\n  {clock_line}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app_with, key, template, text};
    use super::*;
    use vix_input::KeyCode;

    /// T1095: a file that cannot be read as text is not taken for an empty one
    /// and overwritten, and the captured text comes back in the review buffer.
    #[test]
    fn a_capture_never_overwrites_a_file_it_cannot_read() {
        let (d, mut app) = app_with("capture-unreadable", &[("a.org", "* a\n")]);
        let latin1: &[u8] = b"* caf\xe9\n";
        std::fs::write(d.join("old.org"), latin1).unwrap();
        for target in [
            "file:old.org",
            "file+headline:old.org#Inbox",
            "file+datetree:old.org",
        ] {
            app.prompt = None;
            let before = app.messages.items.len();
            let mut t = template("f", target, "* thought");
            t.clock_in = true;
            app.settings.org_capture_templates = vec![t];
            app.start_capture_by_key("f");
            assert_eq!(std::fs::read(d.join("old.org")).unwrap(), latin1);
            assert_eq!(app.messages.items.len(), before + 1, "{target}");
            let prompt = app.prompt.as_ref().unwrap();
            assert_eq!(prompt.kind, PromptKind::OrgCaptureReview);
            assert_eq!(prompt.input, "* thought", "{target}");
        }
        // Once the file reads, the same text files, with one clock line.
        std::fs::write(d.join("old.org"), "* café\n").unwrap();
        app.prompt_key(key(KeyCode::Enter));
        let filed = std::fs::read_to_string(d.join("old.org")).unwrap();
        assert!(filed.starts_with("* café\n"), "{filed}");
        assert!(filed.contains("thought"), "{filed}");
        assert_eq!(filed.matches("CLOCK:").count(), 1, "{filed}");
        assert!(app.prompt.is_none());
    }

    /// T1095: a capture at the cursor of a buffer that takes no text goes into
    /// a new, unsaved buffer.
    #[test]
    fn a_capture_over_a_read_only_buffer_opens_a_new_one() {
        let (_d, mut app) = app_with("capture-read-only", &[("a.org", "* a\n")]);
        app.editor.active_tab_mut().unwrap().read_only = true;
        app.settings.org_capture_templates = vec![template("k", "cursor", "* thought")];
        app.start_capture_by_key("k");
        assert_eq!(text(&app), "* thought\n");
        let tab = app.editor.active_tab().unwrap();
        assert!(tab.path.is_none() && tab.dirty);
    }

    /// T1095: an archive file that cannot be read keeps its entries, and the
    /// subtree stays where it is.
    #[test]
    fn archiving_never_overwrites_an_archive_it_cannot_read() {
        let (d, mut app) = app_with("archive-unreadable", &[("a.org", "* one\n* two\n")]);
        let latin1: &[u8] = b"* caf\xe9\n";
        std::fs::write(d.join("a.org_archive"), latin1).unwrap();
        app.org_action("org.archive.subtree");
        assert_eq!(std::fs::read(d.join("a.org_archive")).unwrap(), latin1);
        assert_eq!(text(&app), "* one\n* two\n");
    }
}
