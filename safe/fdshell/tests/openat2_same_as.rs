#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::process::{Command, Output};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn scratch() -> Scratch {
    let guard = testutil::scratch("openat2-sameas");
    std::fs::write(guard.join("a"), b"same").unwrap();
    std::fs::write(guard.join("b"), b"same").unwrap();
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

/// Same file: the check passes, the capture is committed, and both fds name
/// the same inode.
#[test]
fn same_as_match_commits_capture() {
    let dir = scratch();
    let out = run(
        &dir,
        "builtin openat2 --flags O_RDONLY a %>%ref; \
         builtin openat2 --same-as %ref --flags O_RDONLY a %>%f; \
         builtin echo rc=$?; \
         if test %f -fdeq %ref; then printf same; fi",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    let out = stdout(&out);
    assert!(out.contains("rc=0"), "stdout={out:?}");
    assert!(out.contains("same"), "stdout={out:?}");
}

/// Different file (same size, different inode): the builtin fails and the
/// stderr carries the mismatch message.
#[test]
fn same_as_mismatch_fails() {
    let dir = scratch();
    let out = run(
        &dir,
        "builtin openat2 --flags O_RDONLY a %>%ref; \
         builtin openat2 --same-as %ref --flags O_RDONLY b; \
         builtin echo rc=$?",
    );
    let err = stderr(&out);
    let out = stdout(&out);
    assert!(out.contains("rc=1"), "stdout={out:?} stderr={err}");
    assert!(
        err.contains("same file as the --same-as reference fd"),
        "stderr={err:?}"
    );
}

/// Mismatch with a ` %>%f` capture: the capture is never committed. Captures
/// are only applied to a child that exited 0 (`postlaunch`), so the
/// incomplete-capture machinery does not run — the child's exit code
/// propagates, same as any failing delegated builtin (e.g. openat2 ENOENT).
#[test]
fn same_as_mismatch_with_capture_never_commits() {
    let dir = scratch();
    let out = run(
        &dir,
        "builtin openat2 --flags O_RDONLY a %>%ref; \
         builtin openat2 --same-as %ref --flags O_RDONLY b %>%f; \
         builtin echo rc=$?",
    );
    let err = stderr(&out);
    let out = stdout(&out);
    assert!(out.contains("rc=1"), "stdout={out:?} stderr={err}");
    assert!(
        err.contains("same file as the --same-as reference fd"),
        "stderr={err:?}"
    );
    assert!(!err.contains("incomplete capture"), "stderr={err:?}");
}
