#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The two halves of the prompt boundary that can be answered in-process: the decision
//! table (what a row's state asks the boundary to do) and the gate (whether the boundary
//! runs at all). The lines they produce are the pty rows of `tests/job_control.rs`.

use super::*;

/// The pid this test process runs as: `ShellState::new()` seeds `shell_pid` with the same
/// answer, so the pair names the process that owns the state — the shell itself.
fn self_pid() -> sys::Pid {
    sys::env::getpid()
}

/// A state with the two facts the gate reads: the interactive flag (the seed's) and the
/// monitor bit (the mode, task #684). A fresh state has no cached terminal, and the gate
/// never asks for one.
fn shell(interactive: bool, monitor: bool) -> ShellState {
    let mut state = ShellState::new();
    state.interactive = interactive;
    if monitor {
        state.options |= crate::options::MONITOR;
    }
    state
}

/// A stop is said, and its row stays in the table — bash's `jobs` still lists a stopped
/// job afterwards (measured), so the boundary reports and keeps.
#[test]
fn a_stop_is_said_and_the_row_stays() {
    assert_eq!(action(&JobState::Stopped), Action::Say);
}

/// A termination is said together with the removal and the reap the `jobs` listing's
/// report-then-forget rule uses (LESSONS: "Report-then-forget removal must reap") — and the
/// reap is also the last word: a child the shell has already waited for (the `fg` shape)
/// leaves nothing to tell, which is what bash does with it (measured).
#[test]
fn a_termination_is_said_with_its_reap() {
    assert_eq!(action(&JobState::Terminated), Action::SayIfReaped);
}

/// A live job is nothing to report: no row, no line. A continuation has no arm either —
/// bash prints no `Continued` notification (measured), so the table has none either.
#[test]
fn a_live_job_is_silent() {
    assert_eq!(action(&JobState::Running), Action::Silent);
}

/// The gate opens for the shell the mode describes: interactive, with the bit on — bash's
/// interactive `$-` carries `m` (task #684's seed), and that is the shape that reports.
#[test]
fn the_gate_opens_for_an_interactive_shell_with_the_bit() {
    assert!(speaks(&shell(true, true), &self_pid()));
}

/// `set +m` inside an interactive shell closes it (measured): the mode is the bit, and the
/// boundary is the mode's, so nothing is said before the prompt.
#[test]
fn the_gate_shuts_when_the_bit_is_off() {
    assert!(!speaks(&shell(true, false), &self_pid()));
}

/// And a non-interactive shell keeps the bit off by default, so the boundary never runs
/// there — bash's `-c` shell prints nothing at a prompt it does not have.
#[test]
fn the_gate_shuts_for_a_non_interactive_shell() {
    assert!(!speaks(&shell(false, true), &self_pid()));
}

/// The pid half is the mode's own rule, unchanged (task #684): a forked `$(…)` subshell is
/// not the shell, so its boundary says nothing.
#[test]
fn the_gate_shuts_for_a_forked_pid() {
    let subshell = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(!speaks(&shell(true, true), &subshell));
}

/// The launch line's gate is interactivity plus the pid half, and **not** the monitor bit:
/// POSIX 2.9.3.1's `[%d] %d` requirement keys on interactivity alone, and bash measures the
/// same — the line is printed under `set +m` too (2026-12-15). This is the row that
/// separates the launch gate from [`speaks`], which adds the mode.
#[test]
fn the_launch_gate_is_the_mode_bit_and_not_its_condition() {
    assert!(speaks_launch(&shell(true, false), &self_pid()));
    assert!(
        !speaks(&shell(true, false), &self_pid()),
        "the boundary's gate does shut here, so the two gates differ"
    );
}

/// A non-interactive shell keeps the launch line shut too: `bash -c 'sleep 100 &'` prints
/// nothing (measured), and the `-c` rows of `tests/async.rs` and friends depend on it.
#[test]
fn the_launch_gate_shuts_for_a_non_interactive_shell() {
    assert!(!speaks_launch(&shell(false, true), &self_pid()));
}

/// The pid half is the same one the boundary's gate carries: a forked `$(…)` subshell says
/// nothing (measured: `echo $(sleep 1 & echo hi)` prints no launch line), and so does a
/// nested child's own background list.
#[test]
fn the_launch_gate_shuts_for_a_forked_pid() {
    let subshell = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(!speaks_launch(&shell(true, true), &subshell));
}
