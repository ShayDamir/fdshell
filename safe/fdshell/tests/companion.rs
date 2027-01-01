#![allow(clippy::unwrap_used)]

use std::os::unix::fs::symlink;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// The binary under a `fdshell-companion` name, so argv0 dispatch
/// (task #946) runs the reference companion instead of the shell.
fn companion_link(dir: &std::path::Path) -> std::path::PathBuf {
    let link = dir.join("fdshell-companion");
    symlink(BIN, &link).unwrap();
    link
}

fn run_companion(link: &std::path::Path, env: &[(&str, &str)]) -> i32 {
    let output = Command::new(link)
        .envs(env.iter().copied())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .unwrap();
    output.status.code().unwrap_or(-1)
}

#[test]
fn no_hand_off_env_exits_2_without_serving() {
    let dir = testutil::scratch("companion-dispatch");
    let link = companion_link(&dir);
    assert_eq!(run_companion(&link, &[]), 2);
}

#[test]
fn a_missing_dirfd_exits_2() {
    let dir = testutil::scratch("companion-partial");
    let link = companion_link(&dir);
    assert_eq!(run_companion(&link, &[("FDSHELL_COMPANION_SOCK", "10")]), 2);
}

#[test]
fn a_non_numeric_fd_exits_2() {
    let dir = testutil::scratch("companion-garbage");
    let link = companion_link(&dir);
    assert_eq!(
        run_companion(
            &link,
            &[
                ("FDSHELL_COMPANION_SOCK", "not-a-number"),
                ("FDSHELL_COMPANION_DIRFD", "11"),
            ]
        ),
        2
    );
}

#[test]
fn the_shell_itself_is_unchanged_by_the_dispatch() {
    let output = Command::new(BIN)
        .args(["-c", "echo shell-alive"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "shell-alive\n");
}
