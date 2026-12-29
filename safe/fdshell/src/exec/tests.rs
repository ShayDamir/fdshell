#![allow(clippy::unwrap_used)]

use super::{exec_fd, resolve_path};
use crate::error::child_process::ChildProcessError;
use crate::state::{HashPin, ShellState};
use hashbrown::HashMap;
use std::ffi::CString;
use std::os::unix::fs::PermissionsExt;
use sys::ImportedStr;
use sys::ShortCStr;
use sys::siginfo::WaitStatus;
use testutil::scratch;

/// A fresh shell state with the inherited environment cleared: the search reads
/// `PATH` through the variable table, so a test that does not set it gets the
/// built-in default instead of the harness's own `PATH`.
fn state() -> ShellState {
    let mut state = ShellState::new();
    state.environ.clear();
    state
}

const HELPER: &str = env!("EXEC_OK_PATH");

fn setup(dir: &std::path::Path) -> CString {
    let helper = dir.join("mybin");
    std::fs::copy(HELPER, &helper).unwrap();
    CString::new(helper.to_str().unwrap()).unwrap()
}

fn exec_child(f: impl FnOnce()) {
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            f();
            sys::exit(1);
        }
        Some(pidfd) => {
            let status = pidfd.wait_pidfd().unwrap();
            match status {
                WaitStatus::Exited(42) => {}
                other => panic!("unexpected status {}", other.exit_code()),
            }
        }
    }
}

#[test]
fn resolve_path_finds_absolute() {
    let dir = scratch("exec-test");
    let abs = setup(&dir);
    let mut bin = ShortCStr::new();
    bin.push(abs.as_ref());
    let fd = resolve_path(&bin, &state()).unwrap();
    fd.verify().unwrap();
}

#[test]
fn resolve_path_finds_dot_slash() {
    let dir = scratch("exec-test");
    setup(&dir);
    let old = std::env::current_dir().unwrap();
    std::env::set_current_dir(&*dir).unwrap();
    let fd = resolve_path(&c"./mybin".into(), &state()).unwrap();
    fd.verify().unwrap();
    std::env::set_current_dir(&old).unwrap();
}

// -- get_environ tests (no fork) --

#[test]
fn exec_fd_with_exports() {
    let dir = scratch("exec-test");
    let abs = setup(&dir);
    let mut bin = ShortCStr::new();
    bin.push(abs.as_ref());
    let fd = resolve_path(&bin, &state()).unwrap();

    let mut exports_map = HashMap::new();
    exports_map.insert(
        c"EXPORTED_VAR".into(),
        Some(ImportedStr::shell(c"hello_world".into())),
    );
    exec_child(|| {
        match exec_fd(
            &fd,
            &[&abs],
            &[],
            &exports_map,
            &Default::default(),
            None,
            None,
        ) {
            Ok(()) => {}
            Err(report) => sys::exit(report.current_context().exit_code()),
        }
    });
}

#[test]
fn resolve_path_missing_absolute() {
    let dir = scratch("exec-test");
    setup(&dir);
    let report = match resolve_path(&c"/nonexistent-xxxxxxxx/binary".into(), &state()) {
        Err(report) => report,
        Ok(_) => panic!("expected Err"),
    };
    assert!(matches!(
        report.current_context(),
        ChildProcessError::NotFound(_)
    ));
}

#[test]
fn resolve_path_missing_dot_slash() {
    let dir = scratch("exec-test");
    let old = std::env::current_dir().unwrap();
    std::env::set_current_dir(&*dir).unwrap();
    let report = match resolve_path(&c"./nope-xxxxxxxx".into(), &state()) {
        Err(report) => report,
        Ok(_) => panic!("expected Err"),
    };
    assert!(matches!(
        report.current_context(),
        ChildProcessError::NotFound(_)
    ));
    std::env::set_current_dir(&old).unwrap();
}

#[test]
fn resolve_path_empty_name_is_not_found() {
    // A bare PATH directory is openable, so an empty name must not resolve to
    // one; it fails like any unknown command.
    let report = match resolve_path(&ShortCStr::new(), &state()) {
        Err(report) => report,
        Ok(_) => panic!("expected Err"),
    };
    assert!(matches!(
        report.current_context(),
        ChildProcessError::NotFound(_)
    ));
}

// -- exec tests (fork + exec_fd) -- sequential in one test to avoid races

#[test]
fn exec_with_paths() {
    let dir = scratch("exec-test");
    let abs = setup(&dir);

    exec_child(|| {
        let mut bin = ShortCStr::new();
        bin.push(abs.as_ref());
        let fd = resolve_path(&bin, &state()).unwrap();
        match exec_fd(
            &fd,
            &[&abs],
            &[],
            &HashMap::new(),
            &Default::default(),
            None,
            None,
        ) {
            Ok(()) => {}
            Err(report) => sys::exit(report.current_context().exit_code()),
        }
    });

    let cd = std::env::current_dir().unwrap();
    std::env::set_current_dir(&*dir).unwrap();
    exec_child(|| {
        let fd = resolve_path(&c"./mybin".into(), &state()).unwrap();
        match exec_fd(
            &fd,
            &[c"mybin"],
            &[],
            &HashMap::new(),
            &Default::default(),
            None,
            None,
        ) {
            Ok(()) => {}
            Err(report) => sys::exit(report.current_context().exit_code()),
        }
    });
    std::env::set_current_dir(&cd).unwrap();
}

#[test]
fn exec_script_via_resolve_fd() {
    let dir = scratch("exec-test");
    let script_path = dir.join("script.sh");
    std::fs::write(&script_path, b"#!/bin/sh\nexit 42\n").unwrap();
    {
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();
    }
    let script_cs = CString::new(script_path.to_str().unwrap()).unwrap();

    exec_child(|| {
        let mut script_bin = ShortCStr::new();
        script_bin.push(script_cs.as_ref());
        let fd = resolve_path(&script_bin, &state()).unwrap();
        match exec_fd(
            &fd,
            &[&script_cs],
            &[],
            &HashMap::new(),
            &Default::default(),
            None,
            None,
        ) {
            Ok(()) => {}
            Err(report) => sys::exit(report.current_context().exit_code()),
        }
    });
}

#[test]
fn resolve_path_hash_pin_hit_without_path_entry() {
    let dir = scratch("exec-test");
    let abs = setup(&dir);
    let mut name = ShortCStr::new();
    name.push(c"mybin");
    let mut path = ShortCStr::new();
    path.push(abs.as_ref());
    let mut pinned = state();
    pinned
        .hash_table
        .insert(name.clone(), HashPin::name_only(path));
    // No `mybin` on PATH: resolution succeeds only through the pin.
    let report = match resolve_path(&name, &state()) {
        Err(report) => report,
        Ok(_) => panic!("without a table entry the bare name must not resolve"),
    };
    assert!(matches!(
        report.current_context(),
        ChildProcessError::NotFound(_)
    ));
    let fd = resolve_path(&name, &pinned).unwrap();
    fd.verify().unwrap();
}

#[test]
fn resolve_path_hash_bypassed_for_paths() {
    let dir = scratch("exec-test");
    let abs = setup(&dir);
    let mut name = ShortCStr::new();
    name.push(abs.as_ref());
    let mut pinned = state();
    let mut junk = ShortCStr::new();
    junk.push(c"/nonexistent-hash-pin");
    pinned
        .hash_table
        .insert(name.clone(), HashPin::name_only(junk));
    // A name containing `/` bypasses the table: the pin must be ignored.
    let fd = resolve_path(&name, &pinned).unwrap();
    fd.verify().unwrap();
}
