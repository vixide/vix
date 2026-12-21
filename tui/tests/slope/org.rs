//! Org's whole-file views cost at most in proportion to the file: Column
//! View and the agenda over 500 and 4,000 headlines. Each of them once read
//! the whole file again for every headline (its `#+TODO:` keywords, its
//! category, an inherited property, the ancestors' tags, a summary written
//! back), which took Column View over a 5,000-headline file 11.6 s.

use super::{Class, check};
use std::fmt::Write as _;

/// A file of `n` headlines: projects of four tasks, with tags, a category
/// on every tenth project, efforts, schedules and a clock line.
fn org_file(n: usize) -> String {
    let mut out = String::from("#+TITLE: slope\n#+TODO: TODO NEXT | DONE\n");
    for p in 0..n / 5 {
        writeln!(out, "* NEXT Project {p} :work:").unwrap();
        if p % 10 == 0 {
            writeln!(out, ":PROPERTIES:\n:CATEGORY: area{p}\n:END:").unwrap();
        }
        for t in 0..4 {
            writeln!(out, "** TODO Task {p}.{t} :t{t}:\nSCHEDULED: <2026-12-2{t} Mon>\n:PROPERTIES:\n:EFFORT: 0:30\n:END:\nCLOCK: [2026-12-20 Sun 09:00]--[2026-12-20 Sun 10:00] =>  1:00").unwrap();
        }
    }
    out
}

#[test]
fn column_view_grows_at_most_with_the_file() {
    let spec = vix_org::parse_columns_spec(
        "#+COLUMNS: %ITEM %TODO %PRIORITY %CATEGORY %ALLTAGS %BLOCKED %CLOCKSUM %EFFORT{:}",
    )
    .expect("a columns spec");
    let verdict = check("org column view", Class::Linear, 500, |n| {
        let text = org_file(n);
        let spec = spec.clone();
        move || {
            let (rows, _) =
                vix_org::build_column_table(&text, 0, &spec, (2026, 12, 21), Some("slope.org"));
            std::hint::black_box(rows);
        }
    });
    if let Err(e) = verdict {
        panic!("{e}");
    }
}

#[test]
fn the_agenda_grows_at_most_with_the_file() {
    let verdict = check("org agenda", Class::Linear, 500, |n| {
        let files = vec![("slope.org".to_string(), org_file(n))];
        move || {
            let view = vix_org::agenda_view(&files, (2026, 12, 21), 7, (2026, 12, 21), 100, 14);
            std::hint::black_box(view);
        }
    });
    if let Err(e) = verdict {
        panic!("{e}");
    }
}
