//! Tests of the Markdown note views (T1043, T1045) on a fixture folder.

use std::path::{Path, PathBuf};

use super::*;
use crate::markdown_links::apply_edits;

const ROOT: &str = "/notes";

fn p(rel: &str) -> PathBuf {
    Path::new(ROOT).join(rel)
}

/// The fixture folder: a small vault with every case the views handle.
fn fixture() -> Vec<(PathBuf, String)> {
    [
        (
            "Ideas.md",
            "---\ntitle: Big Ideas\n---\n# Heading One\n\nSee [[Projects]] and [[Projects#Plans]].\nA block. ^blk1\n",
        ),
        (
            "Projects.md",
            "# Projects\n\n## Plans\n\nBack to [[Ideas]] and [[Ideas#^blk1]].\nBroken [[Nowhere]] and [[Ideas#^nope]].\n[rel](sub/Deep.md) [gone](sub/Gone.md#x) [web](https://x.org/a.md)\n![[diagram.png]]\n",
        ),
        (
            "sub/Deep.md",
            "# Deep\n\nWe talk about big ideas here, and projects.\n`Projects` in code.\n```\nProjects in a fence\n```\n[Projects](../Projects.md) [[#Missing]] [[#Deep]]\n",
        ),
        ("Lonely.md", "# Lonely\n\nNo links at all.\n"),
        ("other/Lonely.md", "# lonely\n\nAlso alone, mentions Projects.\n"),
        ("notes.txt", "[[Ideas]] in a text file is not a note\n"),
    ]
    .into_iter()
    .map(|(r, t)| (p(r), t.to_string()))
    .collect()
}

fn notes() -> Notes {
    Notes::new(ROOT, fixture().into_iter().map(|(p, _)| p))
}

fn rel(path: &Path) -> String {
    path.strip_prefix(ROOT)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn rels(spots: &[Spot]) -> Vec<(String, usize)> {
    spots.iter().map(|s| (rel(&s.file), s.line)).collect()
}

#[test]
fn titles_come_from_front_matter_then_heading_then_stem() {
    assert_eq!(
        title(&p("a.md"), "---\ntitle: \"Quoted\"\n---\n# H\n"),
        "Quoted"
    );
    assert_eq!(
        title(&p("a.md"), "intro\n# The Heading #\n# Second\n"),
        "The Heading"
    );
    assert_eq!(
        title(&p("a.md"), "~~~\n# not a heading\n~~~\n## Two\n"),
        "a"
    );
    assert_eq!(title(&p("dir/My Note.md"), ""), "My Note");
}

#[test]
fn fragments_find_headings_by_text_or_slug_and_blocks_by_id() {
    let text = "# Top\n\n## Plans & Goals\n\npara ^b-1\n- item\n^solo\n";
    assert_eq!(fragment_line(text, "Plans & Goals"), Some(3));
    assert_eq!(fragment_line(text, "plans--goals"), Some(3));
    assert_eq!(fragment_line(text, "Top#Plans & Goals"), Some(3));
    assert_eq!(fragment_line(text, "^b-1"), Some(5));
    assert_eq!(fragment_line(text, "^solo"), Some(7));
    assert_eq!(fragment_line(text, "^none"), None);
    assert_eq!(fragment_line(text, "Absent"), None);
}

#[test]
fn backlinks_split_linked_and_unlinked_like_the_org_compiler() {
    let notes = notes();
    let scan = Scan::new(&notes, fixture());
    assert_eq!(scan.title(&p("Ideas.md")), Some("Big Ideas"));
    let linked = scan.linked(&p("Projects.md"));
    assert_eq!(
        rels(&linked),
        vec![
            ("Ideas.md".to_string(), 6),
            ("Ideas.md".to_string(), 6),
            ("sub/Deep.md".to_string(), 8)
        ]
    );
    // Mentions in prose only: not the code span, the fence, a link's text,
    // the note itself or a text file.
    let unlinked = scan.unlinked(&p("Projects.md"));
    assert_eq!(
        rels(&unlinked),
        vec![
            ("other/Lonely.md".to_string(), 3),
            ("sub/Deep.md".to_string(), 3)
        ]
    );
    assert_eq!(unlinked.get(1).unwrap().col, 34);
    // The title "Big Ideas" is matched without regard to case.
    let ideas = scan.unlinked(&p("Ideas.md"));
    assert_eq!(rels(&ideas), vec![("sub/Deep.md".to_string(), 3)]);
    assert_eq!(
        ideas.first().unwrap().text,
        "We talk about big ideas here, and projects."
    );
}

#[test]
fn linking_a_mention_writes_the_target_and_keeps_the_words() {
    let notes = notes();
    let scan = Scan::new(&notes, fixture());
    let names = scan.names();
    // Two notes are named Lonely: the links name their paths.
    assert!(names.iter().any(|(_, t)| t == "other/Lonely"));
    assert!(names.iter().any(|(_, t)| t == "Lonely"));
    assert!(names.contains(&("Big Ideas".to_string(), "Ideas".to_string())));
    let text = "We talk about big ideas here, and projects.\n";
    let at = text.find("ideas").unwrap();
    let edit = mention_at(text, at, &names).unwrap();
    assert_eq!(edit.text, "[[Ideas|big ideas]]");
    assert_eq!(
        apply_edits(text, &[edit]).unwrap(),
        "We talk about [[Ideas|big ideas]] here, and projects.\n"
    );
    let at = text.find("projects").unwrap();
    assert_eq!(
        mention_at(text, at, &names).unwrap().text,
        "[[Projects|projects]]"
    );
    // Just past the words still counts; elsewhere nothing.
    let end = text.find(" here").unwrap();
    assert!(mention_at(text, end, &names).is_some());
    assert!(mention_at(text, 2, &names).is_none());
    // Already linked: no mention.
    assert!(mention_at("[[Projects]]\n", 3, &names).is_none());
    let exact = mention_at("Projects\n", 0, &names).unwrap();
    assert_eq!(exact.text, "[[Projects]]");
}

#[test]
fn the_health_check_finds_broken_links_orphans_and_duplicate_titles() {
    let notes = notes();
    let scan = Scan::new(&notes, fixture());
    let issues = scan.issues();
    let found: Vec<(IssueKind, String, usize, String)> = issues
        .iter()
        .map(|i| (i.kind, rel(&i.spot.file), i.spot.line, i.detail.clone()))
        .collect();
    let want: Vec<(IssueKind, String, usize, String)> = vec![
        (
            IssueKind::BrokenLink,
            "Projects.md".into(),
            6,
            "[[Nowhere]]".into(),
        ),
        (
            IssueKind::BrokenLink,
            "Projects.md".into(),
            7,
            "[gone](sub/Gone.md#x)".into(),
        ),
        (
            IssueKind::MissingFragment,
            "Projects.md".into(),
            6,
            "[[Ideas#^nope]]".into(),
        ),
        (
            IssueKind::MissingFragment,
            "sub/Deep.md".into(),
            8,
            "[[#Missing]]".into(),
        ),
        (IssueKind::Orphan, "Lonely.md".into(), 1, "Lonely".into()),
        (
            IssueKind::Orphan,
            "other/Lonely.md".into(),
            1,
            "lonely".into(),
        ),
        (
            IssueKind::DuplicateTitle,
            "Lonely.md".into(),
            1,
            "Lonely".into(),
        ),
        (
            IssueKind::DuplicateTitle,
            "other/Lonely.md".into(),
            1,
            "lonely".into(),
        ),
    ];
    assert_eq!(found, want);
    assert!(
        issues
            .iter()
            .filter(|i| i.kind == IssueKind::DuplicateTitle)
            .all(|i| i.count == 2)
    );
}

#[test]
fn following_a_missing_link_names_the_note_to_create() {
    let notes = notes();
    let from = p("sub/Deep.md");
    let at = |text: &str, needle: &str| link_at(text, text.find(needle).unwrap()).unwrap();
    let text = "[[New Idea]] [[deep/Thing.md]] [n](Next.md) [r](/top/Root.md) [[Projects]] [[pic.png]] [u](../../out.md)";
    assert_eq!(
        new_note_path(&notes, &from, &at(text, "New")),
        Some(p("New Idea.md"))
    );
    assert_eq!(
        new_note_path(&notes, &from, &at(text, "deep/")),
        Some(p("deep/Thing.md"))
    );
    assert_eq!(
        new_note_path(&notes, &from, &at(text, "Next")),
        Some(p("sub/Next.md"))
    );
    assert_eq!(
        new_note_path(&notes, &from, &at(text, "/top")),
        Some(p("top/Root.md"))
    );
    assert_eq!(new_note_path(&notes, &from, &at(text, "Projects")), None);
    assert_eq!(new_note_path(&notes, &from, &at(text, "pic")), None);
    assert_eq!(new_note_path(&notes, &from, &at(text, "../../")), None);
    assert_eq!(new_note_text(&p("New Idea.md")), "# New Idea\n");
    assert_eq!(new_note_text(&p("deep/Thing.md")), "# Thing\n");
    // A cursor on the closing bracket is in the link, one past it is not.
    let t = "[[A]] x";
    assert!(link_at(t, 4).is_some());
    assert!(link_at(t, 5).is_none());
}

/// Front matter (closed by `---` or `...`, CRLF too) and fenced code are not
/// prose, and a front matter's title is only read inside it.
#[test]
fn prose_skips_front_matter_and_fences() {
    let prose = |t: &str| {
        prose_lines(t)
            .into_iter()
            .map(|(_, l)| l.trim_end().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(prose("---\ntitle: x\n---\nbody\n"), ["body"]);
    assert_eq!(prose("---\r\ntitle: x\r\n...\r\nbody\r\n"), ["body"]);
    assert_eq!(
        prose("---\n---\nafter\n"),
        ["after"],
        "a second --- closes it"
    );
    assert_eq!(
        prose("text\n---\nmore\n"),
        ["text", "---", "more"],
        "a later --- is prose"
    );
    assert_eq!(front_title("---\na: 1\n...\ntitle: no\n"), None);
    assert_eq!(
        front_title("---\ntitle: 'Yes'\n---\n").as_deref(),
        Some("Yes")
    );
}

/// ATX headings: a space or tab after the #s (or nothing), and a closing
/// run of #s after a blank is not part of the text.
#[test]
fn atx_headings_as_commonmark_reads_them() {
    let texts = |t: &str| {
        headings(t)
            .into_iter()
            .map(|(_, l, s)| (l, s))
            .collect::<Vec<_>>()
    };
    assert_eq!(texts("#\tTab\n"), [(1, "Tab".to_string())]);
    assert_eq!(texts("#nospace\n"), Vec::new());
    assert_eq!(texts("##\n"), [(2, String::new())]);
    assert_eq!(texts("# Title ##\n"), [(1, "Title".to_string())]);
    assert_eq!(texts("# C#\n"), [(1, "C#".to_string())]);
}

/// Mentions are whole words in any case (non-ASCII too), not inside code
/// spans or links.
#[test]
fn mentions_are_whole_words_outside_code_and_links() {
    let names = vec!["Topic".to_string(), "Café".to_string()];
    let found = |t: &str| {
        mentions(t, &names)
            .into_iter()
            .map(|r| t.get(r).unwrap_or_default().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(found("a topic here"), ["topic"]);
    assert!(found("Topics and subtopic").is_empty(), "whole words only");
    assert_eq!(found("at the CAFÉ"), ["CAFÉ"]);
    assert!(
        found("`Topic` [Topic](t.md)").is_empty(),
        "not in code or links"
    );
}

/// A mention right against a code span or a link (no blank between) is
/// still a mention; the case-exact name wins when two differ only in case.
#[test]
fn mentions_touching_code_and_links() {
    let names = vec!["Topic".to_string()];
    let count = |t: &str| mentions(t, &names).len();
    assert_eq!(count("`x`Topic"), 1);
    assert_eq!(count("Topic`x`"), 1);
    assert_eq!(count("Topic `x`"), 1, "a code span elsewhere on the line");
    assert_eq!(count("[a](b.md)Topic"), 1);
    assert_eq!(count("Topic[a](b.md)"), 1);
    let pairs = [
        ("Topic".to_string(), "A".to_string()),
        ("topic".to_string(), "B".to_string()),
    ];
    let edit = mention_at("a topic", 3, &pairs).unwrap();
    assert_eq!(edit.text, "[[B|topic]]", "the case-exact name's target");
}

/// Orphans: a note linking only to itself is one; one with only outgoing
/// links is not. An empty fragment is no missing heading. The scan keeps
/// its notes, and a title and stem that differ only in case are one name.
#[test]
fn orphans_empty_fragments_and_names() {
    let files: Vec<(PathBuf, String)> = [
        ("Self.md", "# Self\n[[Self]]\n"),
        ("Out.md", "# Out\n[x](In.md#)\n"),
        ("In.md", "# in\n"),
    ]
    .into_iter()
    .map(|(r, t)| (p(r), t.to_string()))
    .collect();
    let set = Notes::new(ROOT, files.iter().map(|(f, _)| f.clone()));
    let scan = Scan::new(&set, files);
    assert_eq!(scan.notes().len(), 3);
    let issues = scan.issues();
    let orphans: Vec<String> = issues
        .iter()
        .filter(|i| i.kind == IssueKind::Orphan)
        .map(|i| rel(&i.spot.file))
        .collect();
    assert_eq!(orphans, ["Self.md"]);
    assert!(
        !issues.iter().any(|i| i.kind == IssueKind::MissingFragment),
        "{issues:?}"
    );
    assert_eq!(
        scan.mention_names(&p("In.md")),
        Vec::<String>::new(),
        "too short"
    );
    let one = [(p("Topic.md"), "# topic\n".to_string())];
    let set = Notes::new(ROOT, [p("Topic.md")]);
    let scan = Scan::new(&set, one);
    assert_eq!(
        scan.mention_names(&p("Topic.md")),
        ["Topic"],
        "stem and title, one name"
    );
}
