//! Finding G of the 27 December audit (T1148): a test whose program is missing
//! must not pass without running. Every test that drives a Python mock gets the
//! interpreter from `support/python.rs`, which fails without Python 3; the PDF
//! tests get Poppler from `support/poppler.rs`, which fails without it where
//! CI installed it. Each published crate keeps its own copy of a helper, so the
//! copies are compared here.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The lines of `text` that look for Python or Poppler outside the helpers, or
/// say a test skips without one. Comments are not code and are left alone.
fn own_probes(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.starts_with("//") {
            continue;
        }
        let lower = line.to_lowercase();
        let skips = lower.contains("skipping")
            && ["python", "poppler"]
                .iter()
                .any(|tool| lower.contains(tool));
        let probes = line.contains("Command::new(\"python")
            || line.contains("join(\"python3\").is_file()")
            || line.contains("[\"python3\", \"python\"].into_iter()")
            || line.contains("Poppler::find_on_path()");
        if skips || probes {
            found.push((i + 1, (*line).to_owned()));
        }
    }
    found
}

#[test]
fn the_probe_scan_finds_each_way_a_test_looked_for_its_tool() {
    let planted = "\
        std::process::Command::new(\"python3\")\n\
        // Command::new(\"python3\") in a comment\n\
        eprintln!(\"python3 not available; skipping\");\n\
        if Poppler::find_on_path().is_none() {\n\
        let python = python();\n";
    let lines: Vec<usize> = own_probes(planted).iter().map(|(n, _)| *n).collect();
    assert_eq!(lines, [1, 3, 4]);
}

#[test]
fn a_test_that_needs_python_or_poppler_uses_the_shared_helper() {
    let root = root();
    let mut files = Vec::new();
    rust_files(&root.join("tui/tests"), &mut files);
    // The unit tests in `src` are covered where they are files of their own.
    rust_files(&root.join("tui/src"), &mut files);
    rust_files(&root.join("crates"), &mut files);
    let mut bad = Vec::new();
    let mut scanned = 0;
    for path in files {
        let rel = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let is_test = rel.contains("/tests/") || rel.ends_with("tests.rs");
        if !is_test
            || rel.ends_with("support/python.rs")
            || rel.ends_with("support/poppler.rs")
            || rel.ends_with("tests/required_tools.rs")
        {
            continue;
        }
        scanned += 1;
        for (line, text) in own_probes(&std::fs::read_to_string(&path).unwrap()) {
            bad.push(format!("{rel}:{line}: {text}"));
        }
    }
    assert!(scanned > 100, "only {scanned} test files were scanned");
    assert!(
        bad.is_empty(),
        "these tests can pass without running; use support/python.rs or \
         support/poppler.rs:\n{}",
        bad.join("\n")
    );
}

#[test]
fn every_copy_of_a_tool_helper_is_the_same() {
    let root = root();
    for (helper, crates) in [
        ("python.rs", ["vix-acp", "vix-dap"].as_slice()),
        ("poppler.rs", ["vix-editor"].as_slice()),
    ] {
        let ours = root.join("tui/tests/support").join(helper);
        let original =
            std::fs::read_to_string(&ours).unwrap_or_else(|e| panic!("{}: {e}", ours.display()));
        for name in crates {
            let copy = root.join(format!("crates/{name}/tests/support/{helper}"));
            let text = std::fs::read_to_string(&copy)
                .unwrap_or_else(|e| panic!("{}: {e}", copy.display()));
            assert_eq!(text, original, "{} differs from tui's", copy.display());
        }
    }
}

#[test]
fn the_linux_test_job_installs_poppler_and_requires_it() {
    let workflow = std::fs::read_to_string(root().join(".github/workflows/ci.yml")).unwrap();
    let installs = workflow.matches("apt-get install -y poppler-utils").count();
    let requires = workflow.matches("VIX_REQUIRE_POPPLER: \"1\"").count();
    assert_eq!((installs, requires), (1, 1), "the per-push Linux check job");
}
