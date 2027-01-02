//! The `droiddock` command as a program in a terminal sees it: its text has to
//! arrive through a pipe, which is how Claude reads it.

use std::path::Path;
use std::process::Command;

#[test]
fn the_terminal_command_answers_through_a_pipe() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(if cfg!(windows) { "droiddock.cmd" } else { "droiddock" });
    let text = droiddock_app::shortcut::script(Path::new(env!("CARGO_BIN_EXE_droiddock")));
    std::fs::write(&file, text).unwrap();
    let out = if cfg!(windows) {
        Command::new("cmd").arg("/c").arg(&file).arg("--version").output().unwrap()
    } else {
        Command::new("sh").arg(&file).arg("--version").output().unwrap()
    };
    let said = String::from_utf8_lossy(&out.stdout);
    assert_eq!(said.trim(), concat!("DroidDock ", env!("CARGO_PKG_VERSION")), "{out:?}");
    assert!(out.status.success());
}
