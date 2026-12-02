#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The decisions of job control, pinned in-process: which runs get it, which
//! group a job owns, and what an asynchronous list inherits (task #682). Their
//! effects (`setpgid`, `tcsetpgrp`, `sigaction`) are thin in the module and are pinned
//! by the pty rows of `tests/job_control.rs` and the e2e rows of `tests/async.rs`.

use super::*;

/// The pid this test process runs as: `ShellState::new()` seeds `shell_pid` with the same
/// answer, so the pair names the process that owns the state — the shell itself.
fn self_pid() -> sys::Pid {
    sys::env::getpid()
}

/// A state whose interactive flag is `interactive`, with what bash seeds on for an
/// interactive shell (the monitor bit, `repl/run/seed.rs` — measured `imBHs`, task
/// #684); a fresh one has no cached terminal.
fn shell(interactive: bool) -> ShellState {
    let mut state = ShellState::new();
    state.interactive = interactive;
    if interactive {
        state.options |= crate::options::MONITOR;
    }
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

/// Neither side alone turns the mode on: the bit and the pid both have to say the
/// forking process is the shell (the interactive side rides the seed's bit, task #684).
#[test]
fn neither_side_alone_turns_it_on() {
    let subshell = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(job_control(&shell(true), &self_pid()));
    assert!(!job_control(&shell(true), &subshell));
    assert!(!job_control(&shell(false), &self_pid()));
    assert!(!job_control(&shell(false), &subshell));
}

/// The bit is the mode — it needs no terminal and no interactive flag. Measured on bash
/// 5.3.20 on this host (2026-12-02): a `bash -c` with `set -m` gives its jobs their own
/// groups off a tty (the piped-stdin rows of `tests/job_control.rs`).
#[test]
fn monitor_on_off_a_tty_turns_it_on() {
    let mut state = shell(false);
    state.options |= crate::options::MONITOR;
    assert!(job_control(&state, &self_pid()));
}

/// And the interactive flag alone does not hold the mode: bash's `set +m` inside an
/// interactive shell turns job control back off (measured, 2026-12-02 — the flag stays
/// `i`, the `m` is gone).
#[test]
fn interactive_with_monitor_off_has_none() {
    let mut state = shell(true);
    state.options &= !crate::options::MONITOR;
    assert!(!job_control(&state, &self_pid()));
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

/// With the mode **off** — a `-c` shell's default — an asynchronous list inherits the ignored
/// `SIGINT`/`SIGQUIT` (Austin Group #750), so the applier has two signals to install.
#[test]
fn mode_off_ignores_the_two_signals_for_an_async_list() {
    assert!(async_list_ignores(&shell(false)));
}

/// With the mode **on**, the list inherits the shell's own actions and the decision says there is
/// nothing to install (bash measures the same split; the e2e rows of `tests/async.rs` pin both
/// sides, one row per signal).
#[test]
fn mode_on_inherits_instead_of_ignoring() {
    assert!(!async_list_ignores(&shell(true)));
}

/// The predicate is fed the **state's** pid, never `getpid()`. In a forked child the two differ,
/// and feeding `getpid()` there would silently turn the mode off for the child's own lists — so
/// the mode on with a state whose pid is not this process's must still answer "nothing to install".
#[test]
fn the_pid_half_never_decides_it() {
    let mut state = shell(true);
    state.shell_pid = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(!async_list_ignores(&state));
}
