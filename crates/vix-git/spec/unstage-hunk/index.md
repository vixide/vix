# Unstage Hunk

Git action `git.unstage_hunk`.

Unstage just the diff hunk under the cursor from the git index, leaving the rest
of the file's staged changes and the working tree untouched. The mirror of
[stage-hunk](../stage-hunk/index.md): it replaces the hunk's working-tree lines in
the index blob with the committed text. Safe — it only unstages when the hunk's
lines are present in the index at the expected position.

Run it from **Git → Unstage Hunk**, the command palette, or the action id
`git.unstage_hunk`. Backed by `git::stage_bytes`.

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
