//! Tests of the Markdown link core (T1044).

use std::path::{Path, PathBuf};

use super::*;

const ROOT: &str = "/p";

fn notes(files: &[&str]) -> Notes {
    Notes::new(ROOT, files.iter().map(|f| Path::new(ROOT).join(f)))
}

fn p(rel: &str) -> PathBuf {
    Path::new(ROOT).join(rel)
}

/// `text` of the note `file` after `moves` among `files`.
fn relinked(files: &[&str], moves: &[(&str, &str)], file: &str, text: &str) -> String {
    let before = notes(files);
    let moves: Vec<(PathBuf, PathBuf)> = moves.iter().map(|(a, b)| (p(a), p(b))).collect();
    let relink = Relink::new(&before, &moves);
    apply_edits(text, &relink.edits(&p(file), text)).expect("edits apply")
}

fn at(text: &str, r: std::ops::Range<usize>) -> &str {
    text.get(r).unwrap()
}

fn texts(text: &str) -> Vec<&str> {
    links(text)
        .iter()
        .map(|l| text.get(l.range.clone()).unwrap())
        .collect()
}

#[test]
fn wiki_links_and_their_parts() {
    let text = "See [[Name]], [[Name#Heading]], [[Name#^block]], [[Name|label]] and ![[Pic]].\n";
    let found = links(text);
    assert_eq!(
        texts(text),
        [
            "[[Name]]",
            "[[Name#Heading]]",
            "[[Name#^block]]",
            "[[Name|label]]",
            "![[Pic]]"
        ]
    );
    assert!(found.iter().take(4).all(|l| l.kind == LinkKind::Wiki));
    assert_eq!(found[4].kind, LinkKind::Embed);
    assert!(found.iter().take(4).all(|l| l.path == "Name"));
    assert!(found.iter().all(|l| at(text, l.target.clone()) == l.path));
    assert_eq!(found[1].fragment.as_deref(), Some("Heading"));
    assert_eq!(found[2].fragment.as_deref(), Some("^block"));
    assert_eq!(found[3].label.as_deref(), Some("label"));
    // A table escapes the label's pipe.
    let table = "| [[Name\\|label]] |\n";
    let l = &links(table)[0];
    assert_eq!(
        (l.path.as_str(), l.label.as_deref()),
        ("Name", Some("label"))
    );
    assert_eq!(at(table, l.target.clone()), "Name");
}

#[test]
fn inline_links_with_fragments_titles_and_angle_brackets() {
    let text =
        "[a](x.md) [b](sub/y.md#Part) [c](<my note.md>) [d](my%20note.md \"T\") ![e](i.md)\n";
    let found = links(text);
    assert_eq!(found.len(), 5);
    assert!(found.iter().all(|l| l.kind == LinkKind::Inline));
    assert_eq!(found[0].path, "x.md");
    assert_eq!(found[0].label.as_deref(), Some("a"));
    assert_eq!(found[1].path, "sub/y.md");
    assert_eq!(found[1].fragment.as_deref(), Some("Part"));
    assert_eq!(at(text, found[1].target.clone()), "sub/y.md");
    assert_eq!(
        (found[2].path.as_str(), found[2].angle),
        ("my note.md", true)
    );
    assert_eq!(found[3].path, "my note.md");
    assert_eq!(at(text, found[3].target.clone()), "my%20note.md");
    assert_eq!(at(text, found[4].range.clone()), "![e](i.md)");
    // Not links: an escaped bracket, a bracket with no destination, an
    // unclosed title.
    assert_eq!(links("\\[a](x.md) [b] (x.md) [c](x.md \"open)\n"), []);
}

#[test]
fn code_spans_and_fences_hold_no_links() {
    let text = "\
`[[Old]]` and ``[x](Old.md)`` and [[Real]]
```md
[[InFence]] [y](InFence.md)
```
   ~~~~
[[Tilde]]
~~~~~
`unclosed [[After]]
";
    assert_eq!(texts(text), ["[[Real]]", "[[After]]"]);
    // A backtick fence is closed only by a run at least as long.
    let text = "````
```
[[Inside]]
````
[[Out]]
";
    assert_eq!(texts(text), ["[[Out]]"]);
}

#[test]
fn wiki_links_resolve_by_stem_without_case_shortest_path_first() {
    let n = notes(&["deep/er/Name.md", "a/Name.md", "Other.markdown", "x.txt"]);
    assert_eq!(n.len(), 3, "only Markdown files are notes");
    let from = p("z.md");
    let res = |t: &str| n.resolve(&from, &links(t)[0]);
    assert_eq!(res("[[name]]"), Some(p("a/Name.md")));
    assert_eq!(res("[[NAME.md]]"), Some(p("a/Name.md")));
    assert_eq!(res("[[er/Name]]"), Some(p("deep/er/Name.md")));
    assert_eq!(res("[[deep/er/name|x]]"), Some(p("deep/er/Name.md")));
    assert_eq!(res("[[other]]"), Some(p("Other.markdown")));
    assert_eq!(res("[[Missing]]"), None);
    assert_eq!(res("[[#Heading]]"), None);
}

#[test]
fn inline_links_resolve_from_the_linking_folder_decoded() {
    let n = notes(&["a/b/T.md", "a/My Note.md", "R.md"]);
    let from = p("a/x.md");
    let res = |t: &str| n.resolve(&from, &links(t)[0]);
    assert_eq!(res("[t](b/T.md)"), Some(p("a/b/T.md")));
    assert_eq!(res("[t](./b/../b/T.md#h)"), Some(p("a/b/T.md")));
    assert_eq!(res("[t](../R.md)"), Some(p("R.md")));
    assert_eq!(res("[t](/a/b/T.md)"), Some(p("a/b/T.md")));
    assert_eq!(res("[t](My%20Note.md)"), Some(p("a/My Note.md")));
    assert_eq!(res("[t](<My Note.md>)"), Some(p("a/My Note.md")));
    // Case-insensitive file systems: a path differing only in case.
    assert_eq!(res("[t](B/t.MD)"), Some(p("a/b/T.md")));
    assert_eq!(res("[t](../../R.md)"), None, "outside the project");
    assert_eq!(res("[t](https://x.org/R.md)"), None);
    assert_eq!(res("[t](b/T.txt)"), None);
}

#[test]
fn a_rename_keeps_labels_headings_and_block_references() {
    let files = ["Old.md", "x.md"];
    let text =
        "[[Old]] [[Old#Head|label]] [[old#^blk]] ![[Old]] [[Old.md]] [t](Old.md#Head \"T\")\n";
    assert_eq!(
        relinked(&files, &[("Old.md", "New.md")], "x.md", text),
        "[[New]] [[New#Head|label]] [[New#^blk]] ![[New]] [[New.md]] [t](New.md#Head \"T\")\n"
    );
}

#[test]
fn links_in_code_are_left_alone() {
    let text = "`[[Old]]` [[Old]]\n```\n[[Old]] [t](Old.md)\n```\n";
    let want = "`[[Old]]` [[New]]\n```\n[[Old]] [t](Old.md)\n```\n";
    assert_eq!(
        relinked(&["Old.md", "x.md"], &[("Old.md", "New.md")], "x.md", text),
        want
    );
}

#[test]
fn a_case_only_rename_keeps_wiki_links_and_fixes_paths() {
    let files = ["notes/idea.md", "x.md"];
    let text = "[[idea]] [[Idea]] [t](notes/idea.md)\n";
    assert_eq!(
        relinked(&files, &[("notes/idea.md", "notes/Idea.md")], "x.md", text),
        "[[idea]] [[Idea]] [t](notes/Idea.md)\n"
    );
}

#[test]
fn a_target_moved_to_another_folder() {
    let files = ["a/Note.md", "b/Target.md"];
    let text = "[[Target]] [x](../b/Target.md) [[b/Target|t]]\n";
    assert_eq!(
        relinked(
            &files,
            &[("b/Target.md", "c/d/Target.md")],
            "a/Note.md",
            text
        ),
        "[[Target]] [x](../c/d/Target.md) [[c/d/Target|t]]\n"
    );
}

#[test]
fn a_name_collision_forces_a_path_style_wiki_link() {
    let files = ["notes/Name.md", "deep/er/Name.md", "x.md"];
    let text = "[[Name]] [[Name#H|n]]\n";
    assert_eq!(
        relinked(
            &files,
            &[("notes/Name.md", "archive/old/stuff/Name.md")],
            "x.md",
            text
        ),
        "[[archive/old/stuff/Name]] [[archive/old/stuff/Name#H|n]]\n"
    );
    // A move that makes another note the shortest match keeps a link on
    // the note it named.
    let files = ["a/Name.md", "b/c/Name.md", "x.md"];
    assert_eq!(
        relinked(&files, &[("b/c/Name.md", "Name.md")], "x.md", "[[Name]]\n"),
        "[[a/Name]]\n"
    );
}

#[test]
fn relative_links_from_files_in_different_folders() {
    let files = ["root.md", "sub/x.md", "other/y.md", "sub/T.md"];
    let moves = [("sub/T.md", "lib/T.md")];
    assert_eq!(
        relinked(&files, &moves, "root.md", "[t](sub/T.md)\n"),
        "[t](lib/T.md)\n"
    );
    assert_eq!(
        relinked(&files, &moves, "sub/x.md", "[t](T.md) [u](./T.md)\n"),
        "[t](../lib/T.md) [u](../lib/T.md)\n"
    );
    assert_eq!(
        relinked(
            &files,
            &moves,
            "other/y.md",
            "[t](../sub/T.md) [r](/sub/T.md)\n"
        ),
        "[t](../lib/T.md) [r](/lib/T.md)\n"
    );
}

#[test]
fn a_moved_note_fixes_its_own_relative_links() {
    let files = ["a/Self.md", "a/Other.md"];
    let text = "[o](Other.md) [p](./Other.md) [[Other]] [s](Self.md#top)\n";
    assert_eq!(
        relinked(&files, &[("a/Self.md", "b/c/Self.md")], "a/Self.md", text),
        "[o](../../a/Other.md) [p](../../a/Other.md) [[Other]] [s](Self.md#top)\n"
    );
}

#[test]
fn a_folder_move_and_names_that_need_encoding() {
    let files = ["sub/T.md", "sub/deeper/U.md", "x.md"];
    // A path-style wiki link still matches the end of the new path, so it
    // is right as it is; one through the moved folder's old parent is not.
    let text = "[t](sub/T.md) [u](sub/deeper/U.md) [[sub/deeper/U]] [[sub/T]]\n";
    assert_eq!(
        relinked(&files, &[("sub", "archive/sub")], "x.md", text),
        "[t](archive/sub/T.md) [u](archive/sub/deeper/U.md) [[sub/deeper/U]] [[sub/T]]\n"
    );
    assert_eq!(
        relinked(&files, &[("sub", "box")], "x.md", text),
        "[t](box/T.md) [u](box/deeper/U.md) [[box/deeper/U]] [[box/T]]\n"
    );
    let text = "[t](T.md) [a](<T.md>)\n";
    assert_eq!(
        relinked(
            &["T.md", "x.md"],
            &[("T.md", "My (1) Note.md")],
            "x.md",
            text
        ),
        "[t](My%20%281%29%20Note.md) [a](<My (1) Note.md>)\n"
    );
}

#[test]
fn moved_and_unmoved_paths() {
    let before = notes(&["a/T.md"]);
    let relink = Relink::new(&before, &[(p("a"), p("b"))]);
    assert_eq!(relink.moved(&p("a/T.md")), p("b/T.md"));
    assert_eq!(relink.moved(&p("c.md")), p("c.md"));
    assert_eq!(
        relink.moved(Path::new("/elsewhere/a.md")),
        Path::new("/elsewhere/a.md")
    );
    assert!(relink.after().contains(&p("b/T.md")));
    assert!(!relink.after().contains(&p("a/T.md")));
    assert_eq!(relink.after().files().collect::<Vec<_>>(), [p("b/T.md")]);
    // Nothing that resolves, nothing to do.
    assert_eq!(relink.edits(&p("x.md"), "[[Gone]] [g](gone.md)"), []);
}

#[test]
fn edits_that_overlap_or_split_a_character_do_not_apply() {
    let e = |r: std::ops::Range<usize>| LinkEdit {
        range: r,
        text: "z".into(),
    };
    assert_eq!(
        apply_edits("abcd", &[e(2..3), e(0..1)]).as_deref(),
        Some("zbzd")
    );
    assert_eq!(apply_edits("abcd", &[e(0..2), e(1..3)]), None);
    assert_eq!(apply_edits("é", &[e(1..2)]), None);
}

#[test]
fn percent_coding_round_trips() {
    assert_eq!(percent_decode("a%20b%2"), "a b%2");
    assert_eq!(percent_decode("%+1"), "%+1");
    assert_eq!(percent_decode("%FF"), "%FF", "not UTF-8 once decoded");
    assert_eq!(percent_encode("a b#%.md", false), "a%20b%23%25.md");
    assert_eq!(percent_encode("a b.md", true), "a b.md");
}

/// The parser's edges: escapes and nesting in a link's text and destination,
/// titles, fences and code spans, and wiki links that are not links.
#[test]
fn inline_and_wiki_link_edges() {
    let one = |t: &str| {
        let found = links(t);
        assert_eq!(found.len(), 1, "{t}: {found:?}");
        found.into_iter().next().unwrap()
    };
    assert_eq!(one(r"[a \] b](x.md)").label.as_deref(), Some(r"a \] b"));
    assert_eq!(one("[a [b] c](x.md)").label.as_deref(), Some("a [b] c"));
    assert_eq!(one(r"[t](a\)b.md)").path, r"a\)b.md");
    assert_eq!(one("[t](a(b)c.md)").path, "a(b)c.md");
    assert_eq!(one("[t](x.md 'T')").path, "x.md");
    assert_eq!(one("[t](x.md (T))").path, "x.md");
    assert!(
        links("[t](x.md 'T)").is_empty(),
        "a title that does not end"
    );
    assert!(links("[[]]").is_empty() && links("[[a[b]]").is_empty());
    assert!(
        links("``a`[l](y.md)`` text").is_empty(),
        "inside a double-backtick span"
    );
    assert!(
        links("~~~ `x`\n[l](y.md)\n~~~").is_empty(),
        "a tilde fence may hold backticks"
    );
    assert_eq!(
        links("```js`\n[l](y.md)").len(),
        1,
        "a backtick in a backtick info string: no fence"
    );
    assert_eq!(percent_encode("a<b>.md", true), "a%3Cb%3E.md");
    for out in ["", "https://x.org", "mailto:a@b", "#head"] {
        assert!(external(out), "{out}");
    }
    assert!(!external("a.md"));
}

/// A notes set reports when it is empty; a path written with a leading
/// `./` under an empty root still names its note; an inline link without
/// an extension, or to a URL, names no note.
#[test]
fn notes_emptiness_dot_paths_and_unresolved_links() {
    assert!(notes(&[]).is_empty());
    let set = notes(&["a.md", "b"]);
    assert!(!set.is_empty());
    assert!(!Notes::new("", [PathBuf::from("./a.md")]).is_empty());
    let link = |t: &str| links(t).into_iter().next().unwrap();
    assert_eq!(set.resolve(&p("x.md"), &link("[a](a.md)")), Some(p("a.md")));
    assert_eq!(
        set.resolve(&p("x.md"), &link("[b](b)")),
        None,
        "no extension"
    );
    assert_eq!(
        set.resolve(&p("x.md"), &link("[w](https://x.org/a.md)")),
        None
    );
}
