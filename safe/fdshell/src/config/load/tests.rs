#![allow(clippy::unwrap_used)]

use alloc::string::ToString;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use testutil::Scratch;

use crate::state::ShellState;

use super::load;

/// A fresh shell state behind the cell the loader runs in.
fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// The `CFG` name as the loader's readers spell it.
fn cfg(state: &ShellState) -> Option<ShortCStr> {
    state.var_value(&ShortCStr::from(c"CFG"))
}

/// Write `bytes` to `dir/name` and answer its path as a `ShortCStr`.
fn written(dir: &Scratch, name: &str, bytes: &[u8]) -> ShortCStr {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    ShortCStr::from_vec(path.to_str().unwrap().as_bytes().to_vec()).unwrap()
}

#[test]
fn a_missing_file_is_silent_and_changes_nothing() {
    let guard = testutil::scratch("config-missing");
    let path = guard.join("absent").to_str().unwrap().to_string();
    let path = ShortCStr::from_vec(path.as_bytes().to_vec()).unwrap();
    let cell = cell();
    load(&path, &cell);
    let state = cell.borrow().unwrap();
    assert!(cfg(&state).is_none());
}

#[test]
fn a_config_runs_in_the_current_shell() {
    let guard = testutil::scratch("config-sets");
    let path = written(&guard, "config.fdshell", b"CFG=from-config\n");
    let cell = cell();
    load(&path, &cell);
    let state = cell.borrow().unwrap();
    assert_eq!(
        cfg(&state).map(|v| v.as_bytes().unwrap().to_vec()),
        Some(b"from-config".to_vec())
    );
}

#[test]
fn a_failing_command_reports_and_the_run_goes_on() {
    let guard = testutil::scratch("config-fails");
    let path = written(
        &guard,
        "config.fdshell",
        b"CFG=before\nnosuch-thing-957\nCFG=after\n",
    );
    let cell = cell();
    load(&path, &cell);
    let state = cell.borrow().unwrap();
    assert_eq!(
        cfg(&state).map(|v| v.as_bytes().unwrap().to_vec()),
        Some(b"after".to_vec())
    );
}

#[test]
fn an_errexit_failure_leaves_the_shell_usable() {
    let guard = testutil::scratch("config-errexit");
    let path = written(&guard, "config.fdshell", b"set -e\nfalse\nCFG=never\n");
    let cell = cell();
    load(&path, &cell);
    let state = cell.borrow().unwrap();
    assert!(cfg(&state).is_none());
}

#[test]
fn a_directory_answers_a_read_failure_and_continues() {
    let guard = testutil::scratch("config-dir");
    let dir = guard.join("config.fdshell");
    std::fs::create_dir(&dir).unwrap();
    let path = ShortCStr::from_vec(dir.to_str().unwrap().as_bytes().to_vec()).unwrap();
    let cell = cell();
    load(&path, &cell);
}

#[test]
fn a_nul_byte_answers_a_read_failure_and_continues() {
    let guard = testutil::scratch("config-nul");
    let path = written(&guard, "config.fdshell", b"CFG=1\x00\n");
    let cell = cell();
    load(&path, &cell);
    let state = cell.borrow().unwrap();
    assert!(cfg(&state).is_none());
}

#[test]
fn a_non_enoent_open_failure_is_reported_and_continues() {
    let guard = testutil::scratch("config-notdir");
    let blocker = written(&guard, "blocker", b"x");
    let path = ShortCStr::concat(&[&blocker, &ShortCStr::from(c"/config.fdshell")]);
    let cell = cell();
    load(&path, &cell);
}
