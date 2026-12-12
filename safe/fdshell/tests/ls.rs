#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::process::{Command, Output};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn scratch() -> Scratch {
    let guard = testutil::scratch("ls");
    std::fs::create_dir_all(guard.join("sub")).unwrap();
    for name in ["alpha", "beta", "gamma"] {
        std::fs::write(guard.join("sub").join(name), name.as_bytes()).unwrap();
    }
    guard
}

fn run(dir: &std::path::Path, script: &str) -> Output {
    Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    str::from_utf8(&out.stdout).unwrap().to_string()
}

fn stderr(out: &Output) -> String {
    str::from_utf8(&out.stderr).unwrap().to_string()
}

/// Path form opens the directory itself and prints each entry name on a line.
#[test]
fn path_form_lists_entries() {
    let dir = scratch();
    let out = run(&dir, "builtin ls sub");
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr(&out));
    let s = stdout(&out);
    for name in [".", "..", "alpha", "beta", "gamma"] {
        assert!(s.lines().any(|line| line == name), "output={s:?}");
    }
}

/// Fd form lists the entries behind an open directory fd variable.
#[test]
fn fd_form_lists_entries() {
    let dir = scratch();
    let out = run(
        &dir,
        "builtin openat2 --flags O_RDONLY sub %>%d; builtin ls %d",
    );
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr(&out));
    let s = stdout(&out);
    assert!(s.lines().any(|line| line == "alpha"), "output={s:?}");
    assert!(s.lines().any(|line| line == "gamma"), "output={s:?}");
}

/// An unset fd variable fails with a message and rc 1.
#[test]
fn unset_fd_var_errors() {
    let dir = scratch();
    let out = run(&dir, "builtin ls %nope");
    assert_eq!(out.status.code(), Some(1), "script=ls %nope");
    assert!(
        stderr(&out).contains("no fd variable with that name is set"),
        "stderr={}",
        stderr(&out)
    );
}

/// A regular file passed to path form is not a directory: O_DIRECTORY fails the
/// open and the builtin returns ENOTDIR (20), matching the syscall-error rc.
#[test]
fn non_directory_errors() {
    let dir = scratch();
    std::fs::write(dir.join("file"), b"x").unwrap();
    let out = run(&dir, "builtin ls file");
    assert_eq!(out.status.code(), Some(20), "script=ls file");
}
