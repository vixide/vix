use super::*;

#[test]
fn slugify_normalizes() {
    assert_eq!(slugify("Hello, World!"), "hello-world");
    assert_eq!(slugify("  Spaced   Out  "), "spaced-out");
    assert_eq!(slugify("café_2024"), "caf-2024");
    assert_eq!(slugify("!!!"), "node");
    assert_eq!(add_filetag("#+title: N\n", ":::"), "#+title: N\n");
    assert_eq!(add_filetag("#+filetags: :a\n", "b"), "#+filetags: :a:b:\n");
}

#[test]
fn nodeify_adds_id_drawer() {
    // No drawer → a fresh one is created beneath the headline.
    let out = nodeify("* Heading\nbody\n", 0, "NID").unwrap();
    assert_eq!(
        out,
        "* Heading\n:PROPERTIES:\n:ID:       NID\n:END:\nbody\n"
    );
    // Existing drawer → the ID is inserted into it.
    let with_drawer = "* H\n:PROPERTIES:\n:FOO: bar\n:END:\n";
    let out = nodeify(with_drawer, 0, "NID").unwrap();
    assert!(out.contains(":ID:       NID"));
    assert!(out.contains(":FOO: bar"));
    // Already a node, or not a headline → None.
    assert!(nodeify(&out, 0, "X").is_none());
    assert!(nodeify("plain line\n", 0, "X").is_none());
}

#[test]
fn all_ids_and_dead_links() {
    let files = vec![
        (
            "a.org".to_string(),
            ":PROPERTIES:\n:ID:       G1\n:END:\n#+title: A\nsee [[id:G2][B]] and [[id:GONE][x]]\n"
                .to_string(),
        ),
        (
            ":b".to_string(),
            ":PROPERTIES:\n:ID:       G2\n:END:\n#+title: B\n".to_string(),
        ),
    ];
    assert_eq!(all_ids(&files[0].1), vec!["G1".to_string()]);
    let report = dead_links(&files);
    assert!(report.contains("Dead Links (1)"));
    assert!(report.contains(":: id:GONE ::"));
    assert!(!report.contains(":: id:G2 ::"), "G2 is defined, not dead");
}

#[test]
fn transclusion_directive() {
    assert_eq!(transclusion("I1", "T"), "#+transclude: [[id:I1][T]]");
}

#[test]
fn parses_title_and_id() {
    let n = new_node("My Note", "ABC-123");
    assert_eq!(node_title(&n).as_deref(), Some("My Note"));
    assert_eq!(node_id(&n).as_deref(), Some("ABC-123"));
    assert_eq!(node_title("nothing here"), None);
}

#[test]
fn node_link_format() {
    assert_eq!(node_link("ID1", "Title"), "[[id:ID1][Title]]");
}

#[test]
fn append_property_creates_and_extends() {
    let n = new_node("N", "I1");
    let a = append_property(&n, "ROAM_ALIASES", "\"alt\"");
    assert!(a.contains(":ROAM_ALIASES: \"alt\""));
    let b = append_property(&a, "ROAM_ALIASES", "\"second\"");
    assert!(b.contains(":ROAM_ALIASES: \"alt\" \"second\""));
    // No drawer present → one is created at the top.
    let c = append_property("#+title: X\n", "ROAM_REFS", "https://e.com");
    assert!(c.starts_with(":PROPERTIES:\n:ROAM_REFS: https://e.com\n:END:\n#+title: X"));
}

#[test]
fn add_filetag_dedups_and_creates() {
    let n = "#+title: N\nbody\n";
    let a = add_filetag(n, "work");
    assert!(a.contains("#+filetags: :work:"));
    // Tag goes right after the title line.
    assert_eq!(a.lines().nth(1), Some("#+filetags: :work:"));
    let b = add_filetag(&a, "urgent");
    assert!(b.contains("#+filetags: :work:urgent:"));
    // Re-adding an existing tag is a no-op.
    assert_eq!(add_filetag(&b, "work"), b);
}

#[test]
fn backlinks_separate_linked_and_unlinked() {
    let files = vec![
        (
            "a.org".to_string(),
            "#+title: A\nSee [[id:T1][Target]] here\n".to_string(),
        ),
        (
            "b.org".to_string(),
            "#+title: B\nI mention Target in prose\n".to_string(),
        ),
        ("c.org".to_string(), "#+title: C\nunrelated\n".to_string()),
    ];
    let out = backlinks("T1", "Target", &files);
    assert!(out.contains("* Linked references (1)"));
    assert!(out.contains("[[file:a.org][a.org]]"));
    assert!(out.contains("* Unlinked references (1)"));
    assert!(out.contains("[[file:b.org][b.org]]"));
    assert!(!out.contains("c.org"));
}

#[test]
fn graph_emits_nodes_and_edges() {
    let files = vec![
        (
            "a.org".to_string(),
            ":PROPERTIES:\n:ID:       T1\n:END:\n#+title: Alpha\nlink [[id:T2][Beta]]\n"
                .to_string(),
        ),
        (
            ":b".to_string(),
            ":PROPERTIES:\n:ID:       T2\n:END:\n#+title: Beta\n".to_string(),
        ),
    ];
    let g = graph(&files);
    assert!(g.contains("flowchart LR"));
    assert!(g.contains("n0[\"Alpha\"]"));
    assert!(g.contains("n1[\"Beta\"]"));
    assert!(g.contains("n0 --> n1"));
    assert!(g.contains("#+begin_src mermaid"));
}

#[test]
fn index_tabulates_titles() {
    let files = vec![
        (
            "z.org".to_string(),
            "#+title: Zebra\n#+filetags: :animal:\n".to_string(),
        ),
        ("a.org".to_string(), "#+title: Apple\n".to_string()),
        ("none.org".to_string(), "no title here\n".to_string()),
    ];
    let idx = index(&files);
    assert!(idx.contains("Roam Nodes (2)"));
    // Sorted by title: Apple before Zebra.
    assert!(idx.find("Apple").unwrap() < idx.find("Zebra").unwrap());
    assert!(idx.contains("| Zebra | [[file:z.org][z.org]] | animal |"));
    assert!(!idx.contains("none.org"));
}

#[test]
fn daily_helpers() {
    assert_eq!(
        daily_filename("2026-06-28").as_deref(),
        Some("2026-06-28.org")
    );
    assert!(daily_template("2026-06-28", "D1").contains("#+title: 2026-06-28"));
    assert_eq!(daily_entry("09:30", "stand-up"), "* 09:30 stand-up\n");
}

#[test]
fn daily_filename_rejects_traversal_and_junk() {
    assert!(is_valid_daily_date("2026-07-12"));
    for bad in [
        "../../../tmp/evil",
        "2026-07-12/../../etc",
        "2026-7-12",      // wrong widths
        "2026_07_12",     // wrong separators
        "20260712",       // no separators
        "abcd-ef-gh",     // non-digits
        "2026-07-12.org", // extra text
        "",
    ] {
        assert!(!is_valid_daily_date(bad), "should reject {bad:?}");
        assert_eq!(daily_filename(bad), None, "no filename for {bad:?}");
    }
}

#[test]
fn graph_label_cannot_break_out_of_the_mermaid_node() {
    let files = vec![(
        "n.org".to_string(),
        ":PROPERTIES:\n:ID: a1\n:END:\n#+title: evil\"] ; click a1 \"x\n".to_string(),
    )];
    let g = graph(&files);
    let label_line = g.lines().find(|l| l.contains("n0[")).expect("node line");
    // The only quotes on the label line are the two that wrap the label.
    assert_eq!(label_line.matches('"').count(), 2, "line: {label_line}");
    assert!(!label_line.contains(']') || label_line.trim_end().ends_with("\"]"));
}
