//! T712: the App's explorer, open, save and git status work against an
//! installed `SshAuthority` whose `ssh` is a fake: a shell script, named by
//! explicit path, that runs the remote command locally the way `sshd` would.
//! No real host is contacted.
//!
//! The authority slot is process-wide, so this is a module of the
//! `authority` test binary (`tests/authority.rs`) and its one `#[test]` holds
//! that binary's slot lock.
#![cfg(all(unix, feature = "tasks"))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use crate::script;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use vix::app::App;
use vix::settings::Settings;
use vix_authority::ssh::{SshAuthority, SshOptions, SshTarget};

/// A fake `ssh` in `dir`: skip the options, the `--` and the host, then run
/// the remote command with `/bin/sh -c`, counting each call in `dir/calls`.
/// While `dir/cut` exists, only the first three bytes of each command's input
/// arrive, as when the link drops mid-upload.
fn fake_ssh(dir: &Path) -> PathBuf {
    let calls = dir.join("calls");
    let cut = dir.join("cut");
    let part = dir.join("part");
    let script = format!(
        "#!/bin/sh\n\
         echo x >> '{}'\n\
         if [ -e '{}' ]; then head -c 3 > '{}'; exec < '{}'; fi\n\
         while [ $# -gt 0 ]; do\n\
           case $1 in --) shift; break ;; -o|-p|-l) shift 2 ;; *) shift ;; esac\n\
         done\n\
         shift\n\
         exec /bin/sh -c \"$*\"\n",
        calls.display(),
        cut.display(),
        part.display(),
        part.display()
    );
    let path = dir.join("fake-ssh");
    script::write(&path, &script).unwrap();
    path
}

#[test]
fn the_app_opens_edits_and_saves_through_an_ssh_authority() {
    let _slot = crate::slot();
    let scratch = vix_fileops::user_dirs::temp_dir()
        .join(format!("vix-authority-ssh-app-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let proj = scratch.join("proj");
    std::fs::create_dir_all(proj.join("src")).unwrap();
    std::fs::write(proj.join("src/main.rs"), "fn main() {}\n").unwrap();
    let options = SshOptions::default()
        .with_program(fake_ssh(&scratch))
        .with_multiplex(false);
    let auth =
        SshAuthority::with_options(SshTarget::new("example.invalid").unwrap(), options).unwrap();
    let previous = vix_authority::install(Arc::new(auth));
    let calls = || std::fs::read_to_string(scratch.join("calls")).map_or(0, |s| s.lines().count());

    let mut app =
        App::new(proj.clone(), Settings::default()).with_session_path(scratch.join("session.toml"));
    let main = proj.join("src/main.rs");
    let before = calls();
    app.open_initial(&main);
    assert!(calls() > before, "the open went through ssh");
    let tab = app.editor.active_tab().unwrap();
    assert_eq!(tab.text(), "fn main() {}\n");

    let area = ratatui::layout::Rect::new(0, 0, 80, 24);
    assert!(app.editor.insert_str("// over ssh\n", area));
    let before = calls();
    app.run_action("file.save");
    assert!(calls() > before, "the save went through ssh");
    assert_eq!(
        std::fs::read_to_string(&main).unwrap(),
        "// over ssh\nfn main() {}\n"
    );

    // T1121: a save whose upload is cut short changes nothing, and the
    // buffer stays unsaved.
    assert!(app.editor.insert_str("// never arrives\n", area));
    std::fs::write(scratch.join("cut"), "").unwrap();
    app.run_action("file.save");
    assert_eq!(
        std::fs::read_to_string(&main).unwrap(),
        "// over ssh\nfn main() {}\n"
    );
    assert!(app.editor.active_tab().unwrap().dirty);

    vix_authority::install(previous);
    let _ = std::fs::remove_dir_all(&scratch);
}
