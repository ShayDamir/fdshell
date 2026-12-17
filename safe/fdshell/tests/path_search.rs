#![allow(clippy::unwrap_used)]

//! The PATH search reads the shell's **variable table** (task #738): the value
//! `$PATH` expands to, the child environment and the lookup are one fact with one
//! source, so an in-script `PATH=` assignment, the append form, the scoped-prefix
//! form and `export` all reach the search — measured in bash 5.3.20, where every
//! row below runs the program. The empty-`PATH` edge is settled here with bash's
//! reading: an empty value searches the working directory only.

use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
/// The helper program `exec_ok` (exits 42), copied into a scratch dir.
const EXEC_OK: &str = env!("EXEC_OK_PATH");

fn scratch() -> Scratch {
    testutil::scratch("path-search")
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

fn stderr(out: &Output) -> String {
    str::from_utf8(&out.stderr).unwrap().to_string()
}

fn stdout(out: &Output) -> String {
    str::from_utf8(&out.stdout).unwrap().to_string()
}

fn run(dir: &std::path::Path, script: &str) -> Output {
    Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
        .output()
        .unwrap()
}

fn runs(dir: &std::path::Path, script: &str) {
    let out = run(dir, script);
    assert_eq!(
        code(&out),
        42,
        "{script:?} stdout={:?} stderr={:?}",
        stdout(&out),
        stderr(&out)
    );
}

/// An assignment in the script reaches the lookup: the program the new `PATH`
/// names runs (the task's row — `getenv` could not see it).
#[test]
fn assigned_path_reaches_the_search() {
    let dir = scratch();
    std::fs::copy(EXEC_OK, dir.join("fdprobe")).unwrap();
    std::fs::set_permissions(dir.join("fdprobe"), PermissionsExt::from_mode(0o755)).unwrap();
    let path = dir.to_str().unwrap().to_string();
    runs(&dir, &format!("PATH={path}; fdprobe"));
}

/// The append form: the expansion reads the inherited `PATH` through the same
/// lookup the search now uses, so both halves agree.
#[test]
fn appended_path_reaches_the_search() {
    let dir = scratch();
    std::fs::copy(EXEC_OK, dir.join("fdprobe")).unwrap();
    std::fs::set_permissions(dir.join("fdprobe"), PermissionsExt::from_mode(0o755)).unwrap();
    let path = dir.to_str().unwrap().to_string();
    runs(&dir, &format!("PATH=\"$PATH:{path}\"; fdprobe"));
}

/// The scoped `PATH=<dir> prog` prefix: applied before the resolve boundary, so
/// the prefix drives the lookup itself (bash parity, measured).
#[test]
fn scoped_path_prefix_drives_the_search() {
    let dir = scratch();
    std::fs::copy(EXEC_OK, dir.join("fdprobe")).unwrap();
    std::fs::set_permissions(dir.join("fdprobe"), PermissionsExt::from_mode(0o755)).unwrap();
    let path = dir.to_str().unwrap().to_string();
    runs(&dir, &format!("PATH={path} fdprobe"));
}

/// The `export` form lands in the string store, so the search sees it too.
#[test]
fn exported_path_reaches_the_search() {
    let dir = scratch();
    std::fs::copy(EXEC_OK, dir.join("fdprobe")).unwrap();
    std::fs::set_permissions(dir.join("fdprobe"), PermissionsExt::from_mode(0o755)).unwrap();
    let path = dir.to_str().unwrap().to_string();
    runs(&dir, &format!("export PATH={path}; fdprobe"));
}

/// An **empty** `PATH` searches the working directory only (task #738): POSIX
/// leaves it implementation-defined, bash searches `.`, so the program beside the
/// shell runs — non-strict and strict alike (the relative `.` entry resolves
/// against the pinned base under strict, the twin of
/// `tests/strict.rs::strict_empty_path_entry_is_the_working_dir`).
#[test]
fn empty_path_searches_the_working_dir() {
    let dir = scratch();
    std::fs::copy(EXEC_OK, dir.join("fdprobe")).unwrap();
    std::fs::set_permissions(dir.join("fdprobe"), PermissionsExt::from_mode(0o755)).unwrap();
    runs(&dir, "PATH=; fdprobe");
    runs(&dir, "PATH=; shopt -s strict; fdprobe");
}

/// `type` prints the resolved path through the shared chain, so an assigned
/// `PATH` is what `type` reports too (bash: `fdprobe is <dir>/fdprobe`).
#[test]
fn type_reports_the_assigned_path() {
    let dir = scratch();
    std::fs::copy(EXEC_OK, dir.join("fdprobe")).unwrap();
    std::fs::set_permissions(dir.join("fdprobe"), PermissionsExt::from_mode(0o755)).unwrap();
    let path = dir.to_str().unwrap().to_string();
    let out = run(&dir, &format!("PATH={path}; type fdprobe"));
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), format!("fdprobe is {path}/fdprobe\n"));
}
