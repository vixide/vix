//! Python 3, which the mock servers are written in: a test that needs it fails
//! without it, instead of passing without running (T1148).

/// The command that runs Python 3.
pub(crate) fn python() -> &'static str {
    // Windows usually has only `python`, and its `python3` may be the Store stub.
    ["python3", "python"]
        .into_iter()
        .find(|p| {
            std::process::Command::new(p)
                .args(["-c", "import sys; sys.exit(sys.version_info[0] != 3)"])
                .output()
                .is_ok_and(|o| o.status.success())
        })
        .unwrap_or_else(|| panic!("this test needs Python 3: put python3 on PATH"))
}
