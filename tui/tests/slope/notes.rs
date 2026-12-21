//! The notes health check and the scan behind backlinks cost at most in
//! proportion to the notes: 500 and 4,000 notes, each linking to three
//! others. Resolving each link once searched every note by name, and the
//! orphan check asked every note whether any other links to it, so 8,000
//! notes took 17 s. The Org-roam graph likewise looked each node up by
//! searching every node (71 ms at 4,000, 8 ms now).

use super::{Class, check};
use std::path::PathBuf;
use vix_roam::markdown_links::Notes;
use vix_roam::markdown_links::notes::Scan;

/// `n` notes under `/notes`, each with a wiki link, a link to a heading, an
/// inline link and a broken link.
fn vault(n: usize) -> (Notes, Vec<(PathBuf, String)>) {
    let root = PathBuf::from("/notes");
    let paths: Vec<PathBuf> = (0..n).map(|i| root.join(format!("n{i}.md"))).collect();
    let notes = Notes::new(&root, paths.clone());
    let texts = paths
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let (a, b, c) = ((i + 1) % n, (i + 7) % n, (i + 13) % n);
            (
                p,
                format!(
                    "# Note {i}\n\nSee [[n{a}]], [[n{b}#Note {b}]], [x](n{c}.md) and [[gone{i}]].\n"
                ),
            )
        })
        .collect();
    (notes, texts)
}

#[test]
fn the_notes_health_check_grows_at_most_with_the_notes() {
    let verdict = check("notes health check", Class::Linear, 500, |n| {
        let (notes, texts) = vault(n);
        move || {
            let scan = Scan::new(&notes, texts.clone());
            std::hint::black_box(scan.issues());
        }
    });
    if let Err(e) = verdict {
        panic!("{e}");
    }
}

#[test]
fn the_roam_graph_grows_at_most_with_the_nodes() {
    let verdict = check("roam graph", Class::Linear, 500, |n| {
        let files: Vec<(String, String)> = (0..n)
            .map(|i| {
                let (a, b) = ((i + 1) % n, (i + 7) % n);
                (format!("n{i}.org"), format!(":PROPERTIES:\n:ID: id{i}\n:END:\n#+title: Note {i}\n\n[[id:id{a}][Next]] [[id:id{b}][Later]] [[id:gone{i}][Gone]]\n"))
            })
            .collect();
        move || {
            std::hint::black_box(vix_roam::graph(&files));
        }
    });
    if let Err(e) = verdict {
        panic!("{e}");
    }
}
