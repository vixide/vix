# Stage Hunk

Git action `git.stage_hunk`.

Stage just the diff hunk under the cursor into the git index, leaving the rest of
the file's changes unstaged and the working tree untouched. Safe: it only stages
when the index still matches HEAD for the hunk's region (otherwise it reports
"index diverged" and does nothing).

Run it from **Git → Stage Hunk**, the command palette, or the action id
`git.stage_hunk`. Backed by `git::stage_bytes` (hash the new index blob and
point the index entry at it). The mirror operation is [unstage-hunk](../unstage-hunk/index.md).

Lines are cut where the hunk's diff cuts them: at `\n`, at `\r\n` and at a lone
`\r` (`vix_git::split_lines`, T1036), the same lines the editor counts, so in a
file with lone-CR (classic Mac OS) or mixed line ends it touches the hunk's own
lines and no others.

The index version is read as a checkout would write it and goes back through
the clean side of the file's attributes, in its own encoding, so a file with a
Git filter, converted line ends or another encoding keeps its other lines
(T1082, [the checked-out text](../index.md#the-checked-out-text-t1082)). When
that text can't be had, or the hunk has a character the encoding lacks, nothing
is staged and the status line says why.
