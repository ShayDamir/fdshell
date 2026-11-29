#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The two decisions of job control, pinned in-process: which runs get it, and which
//! group a job owns. Their effects (`setpgid`, `tcsetpgrp`) are thin here and are pinned
//! by the pty rows of `tests/job_control.rs`.

use super::*;

/// The pid this test process runs as: `ShellState::new()` seeds `shell_pid` with the same
/// answer, so the pair names the process that owns the state — the shell itself.
fn self_pid() -> sys::Pid {
    sys::env::getpid()
}

/// A state whose interactive flag is `interactive`; a fresh one has no cached terminal.
fn shell(interactive: bool) -> ShellState {
    let mut state = ShellState::new();
    state.interactive = interactive;
    state
}

/// The mode belongs to an interactive shell — the row bash switches it on for.
#[test]
fn an_interactive_shell_has_job_control() {
    assert!(job_control(&shell(true), &self_pid()));
}

/// A shell whose input is not a terminal has none: bash answers the same shape with
/// `fg: no job control` at rc 1, and every existing `-c` row stays as it was.
#[test]
fn a_non_interactive_shell_has_none() {
    assert!(!job_control(&shell(false), &self_pid()));
}

/// A forked `$(…)` subshell is not the shell and leaves its children in the group they were
/// born into (measured against bash 5.3.9).
#[test]
fn a_forked_subshell_of_an_interactive_shell_has_none() {
    let subshell = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(!job_control(&shell(true), &subshell));
}

/// Neither side alone turns the mode on: the flag and the pid both have to say the
/// forking process is the interactive shell.
#[test]
fn neither_side_alone_turns_it_on() {
    let subshell = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(job_control(&shell(true), &self_pid()));
    assert!(!job_control(&shell(true), &subshell));
    assert!(!job_control(&shell(false), &self_pid()));
    assert!(!job_control(&shell(false), &subshell));
}

/// A job's group is named by its **first** process, so a one-member job's group id equals
/// that process's pid and each job's group is its own.
#[test]
fn a_job_group_is_named_by_its_first_process() {
    assert_eq!(
        job_group(&sys::Pid::from_raw(4242)),
        ProcessGroup::from_raw(4242)
    );
    assert_eq!(
        job_group(&sys::Pid::from_raw(4243)),
        ProcessGroup::from_raw(4243)
    );
    assert_ne!(
        job_group(&sys::Pid::from_raw(4242)),
        job_group(&sys::Pid::from_raw(4243))
    );
}
