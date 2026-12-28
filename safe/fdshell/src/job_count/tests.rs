#![allow(clippy::unwrap_used)]

//! The rule table of [`super`], row by row, in-process — the
//! `repl/line/keymap/tests.rs` shape. The delivery to a decorator is
//! `safe/fdshell/tests/starship_pty.rs`'s stub row; the stored `PS1` text is
//! `tests/starship_init.rs`'s.

use super::*;
use alloc::string::String;
use alloc::vec::Vec;

use sys::ShortCStr;

use crate::task::Task;

fn name() -> ShortCStr {
    c"JOBS".into()
}

fn stored_row(state: &ShellState) -> Option<String> {
    state
        .strings
        .get(&name())
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn exported_row(state: &ShellState) -> Option<String> {
    state
        .exports
        .get(&name())
        .and_then(Option::as_ref)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// A live child (exits 0) as a `Task` — the deque's entries own a real pidfd,
/// so a jobs test forks one and reaps it itself (hermetic: no child outlives
/// the test, the `state/jobs/tests.rs` fixture).
fn child_task() -> Task {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(0),
        Some(pidfd) => Task {
            pidfd,
            capture_fd: None,
            report_fd: None,
            child_pid: pid,
            captures: Vec::new(),
            cmd: ShortCStr::from(c""),
            launch_seq: 0,
        },
    }
}

/// Reap every task handed back by a removal (each removal hands back a live
/// child, and every one of them is waited here, so the test leaves no zombie
/// behind).
fn reap(tasks: impl IntoIterator<Item = Task>) {
    for task in tasks {
        let _ = task.pidfd.wait_pidfd_rusage();
    }
}

/// An empty shell writes `"0"` — the plain decimal, store row only: `export
/// -p` lists nothing for it and a child's environment has no row.
#[test]
fn an_empty_shell_writes_zero_in_the_store_only() {
    let live = cell();
    write(&live).unwrap();
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state).as_deref(), Some("0"));
    assert_eq!(exported_row(&state), None);
}

/// Both tables count: one anonymous and one named job write `"2"`, and
/// removing one writes `"1"` on the next boundary.
#[test]
fn both_tables_count_and_a_removal_moves_the_next_boundary() {
    let live = cell();
    {
        let mut state = live.borrow_mut().unwrap();
        state.jobs.push_anon(child_task());
        state
            .jobs
            .insert_named(ShortCStr::from(c"job"), child_task());
    }
    write(&live).unwrap();
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state).as_deref(), Some("2"));
    drop(state);
    let removed = live
        .borrow_mut()
        .unwrap()
        .jobs
        .remove_named(&ShortCStr::from(c"job"))
        .unwrap();
    reap([removed]);
    write(&live).unwrap();
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state).as_deref(), Some("1"));
    // The surviving anonymous job is reaped here, so no child outlives the test.
    drop(state);
    reap(live.borrow_mut().unwrap().jobs.drain_anon());
}

/// A user assignment wins until the next boundary, and the next write
/// repopulates it (the winsize/`CMD_DURATION` refill rule): the value the
/// flag carries is the recorded count, never whatever a user last typed into
/// the name.
#[test]
fn a_user_assignment_is_repopulated_by_the_next_boundary() {
    let live = cell();
    {
        let mut state = live.borrow_mut().unwrap();
        state.set_var(name(), ImportedStr::shell(c"foo".into()));
    }
    write(&live).unwrap();
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state).as_deref(), Some("0"));
}

/// `unset JOBS` takes the name away and the next boundary puts it back, so
/// the prompt never expands an unset name under `set -u`.
#[test]
fn unset_then_a_boundary_restores_the_row() {
    let live = cell();
    write(&live).unwrap();
    live.borrow_mut().unwrap().unset_var(&name());
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state), None);
    drop(state);
    write(&live).unwrap();
    let state = live.borrow().unwrap();
    assert_eq!(stored_row(&state).as_deref(), Some("0"));
}
