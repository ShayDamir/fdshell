//! E2E: the `linkat` builtin — make a named hard link, `O_TMPFILE`
//! invisibility before publish, and the atomic `AT_EMPTY_PATH` publish
//! through a handed-over fd variable (the delegated-child case).

#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::process::{Command, Output};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn scratch() -> Scratch {
    testutil::scratch("linkat-e2e")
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

/// Before the `linkat`, nothing about the half-written temp file is
/// observable in the directory: the `O_TMPFILE` fd has no name.
#[test]
fn tmpfile_is_invisible_until_published() {
    let dir = scratch();
    let out = run(
        &dir,
        "builtin openat2 --dirfd %CWD --flags O_RDWR --flags O_TMPFILE --mode 0600 . %>%t; \
         echo hello >%t; \
         builtin echo rc=$?",
    );
    assert!(stdout(&out).contains("rc=0"), "stdout={:?}", stdout(&out));
    assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 0);
}

/// The atomic-publish recipe: write to an unlinked `O_TMPFILE`, then
/// publish it with `linkat --flags AT_EMPTY_PATH`. The fd crosses into a
/// forked delegated child, where the kernel refuses `AT_EMPTY_PATH` on
/// inherited fds (`ENOENT`) — `linkat_exec` re-opens `--olddirfd` through
/// `/proc/self/fd/N` with `O_PATH` so the publish still succeeds. Before
/// the publish, `ls .` must not list the target; afterwards it holds the
/// written bytes at the `--mode` given to `openat2`.
#[test]
fn atomic_publish_via_tmpfile() {
    let dir = scratch();
    let out = run(
        &dir,
        "builtin openat2 --dirfd %CWD --flags O_RDWR --flags O_TMPFILE --mode 0600 . %>%t; \
         echo hello >%t; \
         builtin ls .; \
         builtin linkat --olddirfd %t --flags AT_EMPTY_PATH \"\" out; \
         builtin echo rc=$?",
    );
    let stdout = stdout(&out);
    assert!(stdout.contains("rc=0"), "stdout={stdout:?}");
    assert!(
        !stdout.contains("out"),
        "target must not be listed before the publish: {stdout:?}"
    );
    assert_eq!(std::fs::read_to_string(dir.join("out")).unwrap(), "hello\n");
    assert_eq!(
        std::fs::metadata(dir.join("out"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}

/// Republishing over the name the first publish created fails `EEXIST`
/// (17): `linkat` has no no-replace flag beyond the existing name.
#[test]
fn publish_twice_is_eexist() {
    let dir = scratch();
    let out = run(
        &dir,
        "builtin openat2 --dirfd %CWD --flags O_RDWR --flags O_TMPFILE --mode 0600 . %>%t; \
         echo hello >%t; \
         builtin linkat --olddirfd %t --flags AT_EMPTY_PATH \"\" out; \
         builtin echo first=$?; \
         builtin linkat --olddirfd %t --flags AT_EMPTY_PATH \"\" out; \
         builtin echo second=$?",
    );
    let stdout = stdout(&out);
    assert!(stdout.contains("first=0"), "stdout={stdout:?}");
    assert!(stdout.contains("second=17"), "stdout={stdout:?}");
    assert_eq!(std::fs::read_to_string(dir.join("out")).unwrap(), "hello\n");
}

/// A named hard link: two names, one inode.
#[test]
fn named_hard_link() {
    let dir = scratch();
    std::fs::write(dir.join("a"), "shared").unwrap();
    let out = run(&dir, "builtin linkat a b; builtin echo rc=$?");
    assert!(stdout(&out).contains("rc=0"), "stdout={:?}", stdout(&out));
    assert_eq!(
        std::fs::metadata(dir.join("a")).unwrap().ino(),
        std::fs::metadata(dir.join("b")).unwrap().ino()
    );
}

/// Parse errors are exit 1 with a report on stderr; `--help` exits 0.
#[test]
fn parse_errors() {
    let dir = scratch();
    let out = run(&dir, "builtin linkat --bad a b");
    assert_eq!(out.status.code(), Some(1));
    assert!(!stderr(&out).is_empty(), "stderr should carry the report");

    let out = run(&dir, "builtin linkat");
    assert_eq!(out.status.code(), Some(0));
    assert!(
        stdout(&out).is_empty(),
        "Help prints nothing: {:?}",
        stdout(&out)
    );
}

/// `--help` exits 0.
#[test]
fn help_flag_exits_zero() {
    let dir = scratch();
    let out = run(&dir, "builtin linkat --help");
    assert_eq!(out.status.code(), Some(0));
}
