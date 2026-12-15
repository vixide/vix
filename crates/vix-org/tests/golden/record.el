;;; record.el --- write one Org golden case's .after.org (T1009) -*- lexical-binding: t -*-
;;
;; Run by scripts/org-goldens as
;;   emacs -Q --batch -l record.el BEFORE.org CASE.cmd AFTER.org
;; with HOME in a temporary folder, TZ=UTC and LC_ALL=C. The clock is fixed
;; at 2026-12-14 09:00 UTC so dates in the output do not depend on the day
;; of the recording. Written for Vix; no Org Mode Zero or Org code.

(require 'org)
(advice-add 'current-time :override
            (lambda () (encode-time (list 0 0 9 14 12 2026 nil nil t))))
(advice-add 'format-time-string :around
            (lambda (orig fmt &optional time zone)
              (funcall orig fmt (or time (current-time)) zone)))
;; Every built-in that reads the clock when given no time: Org's ++ and .+
;; repeaters ask decode-time for "today", which current-time alone missed
;; (a recording on another day moved those dates).
(dolist (fn '(decode-time float-time time-convert current-time-string
              current-time-zone time-to-seconds))
  (advice-add fn :around
              (lambda (orig &optional time &rest rest)
                (apply orig (or time (current-time)) rest))))
;; Time arithmetic reads nil as "now" in C, past the advice above
;; (org-today is time-subtract nil ...).
(dolist (fn '(time-add time-subtract time-less-p time-equal-p))
  (advice-add fn :around
              (lambda (orig a b)
                (funcall orig (or a (current-time)) (or b (current-time))))))

(defun vix-golden--log ()
  "Write a pending state note: Org does it from post-command-hook, which
batch Emacs never runs."
  (when (memq 'org-add-log-note post-command-hook) (org-add-log-note)))

(defun vix-golden--field (spec key)
  "The value of KEY in the case SPEC (`key: value' lines)."
  (when (string-match (format "^%s: *\\(.+\\)$" key) spec)
    (match-string 1 spec)))

(let* ((before (nth 0 command-line-args-left))
       (cmd (nth 1 command-line-args-left))
       (after (nth 2 command-line-args-left))
       (spec (with-temp-buffer (insert-file-contents cmd) (buffer-string)))
       (command (vix-golden--field spec "command"))
       (line (string-to-number (or (vix-golden--field spec "line") "1"))))
  (setq command-line-args-left nil)
  (with-temp-buffer
    ;; Anything Org writes beside the case (an archive file) goes in the
    ;; temporary HOME, never in the checkout.
    (setq default-directory (file-name-as-directory (expand-file-name "~")))
    (insert-file-contents before)
    (org-mode)
    (goto-char (point-min))
    (forward-line (1- line))
    (forward-char (string-to-number (or (vix-golden--field spec "col") "0")))
    (pcase command
      ("todo-done"
       (org-todo 'done)
       ;; The state note is added from post-command-hook, which batch
       ;; Emacs never runs.
       (when (memq 'org-add-log-note post-command-hook) (org-add-log-note)))
      ("promote-subtree" (org-promote-subtree))
      ("demote-subtree" (org-demote-subtree))
      ("priority-up" (org-priority-up))
      ("priority-down" (org-priority-down))
      ("toggle-checkbox" (org-toggle-checkbox))
      ("todo-previous" (org-shiftleft) (vix-golden--log))
      ("todo-next" (org-shiftright) (vix-golden--log))
      ("todo-next-set" (org-shiftcontrolright) (vix-golden--log))
      ("todo-previous-set" (org-shiftcontrolleft) (vix-golden--log))
      ("todo-cycle"
       (org-todo)
       ;; A logged state change is written from post-command-hook, which
       ;; batch Emacs never runs.
       (when (memq 'org-add-log-note post-command-hook) (org-add-log-note)))
      ("day-up" (org-timestamp-up-day))
      ("day-down" (org-timestamp-down-day))
      ("refile"
       ;; org-refile finds the target through the buffer visiting its file.
       (setq buffer-file-name (expand-file-name "case.org" "~"))
       (let ((pos (save-excursion
                    (goto-char (point-min))
                    (forward-line (1- (string-to-number (vix-golden--field spec "target"))))
                    (point))))
         (org-refile nil nil (list "target" buffer-file-name nil pos)))
       (set-buffer-modified-p nil))
      ("agenda"
       ;; Org's agenda of the case as a file named case.org (category
       ;; "case"), from the .cmd's start: for its span: (day or week), no time
       ;; grid, starting on that day; the agenda text is the result.
       (require 'org-agenda)
       (let ((file (expand-file-name "case.org" "~")))
         (write-region (point-min) (point-max) file nil 'silent)
         (setq org-agenda-files (list file)
               org-agenda-use-time-grid nil
               org-agenda-start-on-weekday nil
               org-agenda-window-setup 'current-window)
         (org-agenda-list nil (vix-golden--field spec "start")
                          (let ((span (vix-golden--field spec "span")))
                            (if (string-match-p "^[0-9]+$" span)
                                (string-to-number span)
                              (intern span))))
         (let ((agenda (buffer-substring-no-properties (point-min) (point-max))))
           (with-temp-buffer
             (insert agenda)
             (write-region (point-min) (point-max) after nil 'silent)))
         (kill-buffer)
         (setq after nil)))
      ("archive"
       ;; Only what stays behind is compared; the archive file is Org's own.
       (setq buffer-file-name (expand-file-name "case.org" "~"))
       (org-archive-subtree)
       (set-buffer-modified-p nil))
      ("footnote-new" (org-footnote-new))
      ("new-heading" (end-of-line) (org-insert-heading))
      ("paste-subtree"
       (end-of-line)
       (org-paste-subtree nil (replace-regexp-in-string
                               "\\\\n" "\n" (vix-golden--field spec "clip"))))
      ("schedule" (org-schedule nil (vix-golden--field spec "date")))
      ("deadline" (org-deadline nil (vix-golden--field spec "date")))
      ("close" (let ((org-log-done 'time)) (org-todo 'done)))
      ("sort-alpha" (org-sort-entries nil ?a))
      ("set-property" (org-set-property (vix-golden--field spec "name") (vix-golden--field spec "value")))
      ("update-statistics" (org-update-statistics-cookies 'all))
      ("table-align" (org-table-align))
      ("table-previous-field" (org-table-previous-field))
      ("table-next-row" (org-table-next-row))
      ("table-blank-field" (org-table-blank-field))
      ("table-insert-hline-above" (org-table-insert-hline t))
      ("table-sort-alpha" (org-table-sort-lines nil ?a))
      ("table-sort-numeric" (org-table-sort-lines nil ?n))
      ("table-sort-numeric-reverse" (org-table-sort-lines nil ?N))
      ("table-move-cell-up" (org-table-move-cell-up))
      ("table-move-cell-down" (org-table-move-cell-down))
      ("table-move-cell-left" (org-table-move-cell-left))
      ("table-move-cell-right" (org-table-move-cell-right))
      ("table-next-field" (org-table-next-field))
      ("table-insert-row" (org-table-insert-row))
      ("table-insert-row-below" (org-table-insert-row t))
      ("table-kill-row" (org-table-kill-row))
      ("table-move-row-down" (org-table-move-row-down))
      ("table-move-row-up" (org-table-move-row-up))
      ("table-insert-hline" (org-table-insert-hline))
      ("table-insert-column" (org-table-insert-column))
      ("table-delete-column" (org-table-delete-column))
      ("table-move-column-right" (org-table-move-column-right))
      ("table-move-column-left" (org-table-move-column-left))
      ("table-transpose" (org-table-transpose-table-at-point))
      ("move-subtree-up" (org-move-subtree-up))
      ("move-subtree-down" (org-move-subtree-down))
      ("set-tags" (org-set-tags (vix-golden--field spec "tags")))
      (_ (error "Unknown command %s" command)))
    (when after (write-region (point-min) (point-max) after nil 'silent))))
