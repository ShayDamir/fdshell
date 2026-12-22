#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The decisions of job control, pinned in-process: which runs get it, which
//! group a job owns, and what an asynchronous list inherits (task #682). Their
//! effects (`setpgid`, `tcsetpgrp`, `sigaction`) are thin in the module and are pinned
//! by the pty rows of `tests/job_control.rs` and the e2e rows of `tests/async.rs`.
//!
//! The group's **two halves** (task #781) get rows here too: the decision as data
//! ([`job_controlled`]), and the child-side effect ([`take_the_job_group`]) in a
//! forked child, where a process group is a process-global fact and can be measured.

use super::*;
use core::mem::size_of;

use sys::fork_pidfd::fork_pidfd;
use sys::pipe::pipe2;
use sys::siginfo::WaitStatus;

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
    assert!(shell(true).job_control(&self_pid()));
}

/// A shell whose input is not a terminal has none: bash answers the same shape with
/// `fg: no job control` at rc 1, and every existing `-c` row stays as it was.
#[test]
fn a_non_interactive_shell_has_none() {
    assert!(!shell(false).job_control(&self_pid()));
}

/// A forked `$(…)` subshell is not the shell and leaves its children in the group they were
/// born into (measured against bash 5.3.9).
#[test]
fn a_forked_subshell_of_an_interactive_shell_has_none() {
    let subshell = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(!shell(true).job_control(&subshell));
}

/// Neither side alone turns the mode on: the bit and the pid both have to say the
/// forking process is the shell (the interactive side rides the seed's bit, task #684).
#[test]
fn neither_side_alone_turns_it_on() {
    let subshell = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(shell(true).job_control(&self_pid()));
    assert!(!shell(true).job_control(&subshell));
    assert!(!shell(false).job_control(&self_pid()));
    assert!(!shell(false).job_control(&subshell));
}

/// The bit is the mode — it needs no terminal and no interactive flag. Measured on bash
/// 5.3.20 on this host (2026-12-02): a `bash -c` with `set -m` gives its jobs their own
/// groups off a tty (the piped-stdin rows of `tests/job_control.rs`).
#[test]
fn monitor_on_off_a_tty_turns_it_on() {
    let mut state = shell(false);
    state.options |= crate::options::MONITOR;
    assert!(state.job_control(&self_pid()));
}

/// And the interactive flag alone does not hold the mode: bash's `set +m` inside an
/// interactive shell turns job control back off (measured, 2026-12-02 — the flag stays
/// `i`, the `m` is gone).
#[test]
fn interactive_with_monitor_off_has_none() {
    let mut state = shell(true);
    state.options &= !crate::options::MONITOR;
    assert!(!state.job_control(&self_pid()));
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

// The group's two halves (task #781): the decision as data, and the child-side effect
// measured in a forked child — a process group is a process-global fact, so the row
// reports the child's own `getpgrp()` rather than the call's result.

/// The decision, as data: the forking process reads the mode and the shell-itself rule
/// *before* the fork, so the child carries the answer as a value. `sys::env` has no
/// `getppid`, and a child-side re-derivation from `shell_pid` would diverge for a
/// subshell's own launches.
#[test]
fn the_forking_process_decides_the_group() {
    assert!(job_controlled(&ForkCell::new(shell(true))));
}

/// A subshell's own fork is not the shell: its launches stay in the group they were
/// born into — the async child's, which is what a child-side re-derivation would have
/// changed.
#[test]
fn a_subshells_own_fork_is_not_controlled() {
    let mut state = shell(true);
    state.shell_pid = sys::Pid::from_raw(self_pid().as_raw() + 1);
    assert!(!job_controlled(&ForkCell::new(state)));
}

/// And with the mode off nothing is decided, at any pid: no group is taken.
#[test]
fn the_mode_off_decides_no_group() {
    assert!(!job_controlled(&ForkCell::new(shell(false))));
}

/// The status every effect row ends with: the child reported, so it exited 0.
fn reaped(pidfd: sys::LocalFd) {
    match pidfd.wait_pidfd().unwrap() {
        WaitStatus::Exited(0) => {}
        other => panic!("child exited with status {}", other.exit_code()),
    }
}

/// Fork a child, let it run `report` and send one `i32` back over a pipe, and answer
/// the child's pid, its pidfd and the value read (the `winsize/tests.rs::child_reports`
/// pattern, kept row-local). The pidfd is deliberately **not** waited on: the
/// leader-join row below needs its leader unreaped while the member joins, and a group
/// whose last member has been reaped answers `EPERM` to a join — a live or zombie
/// leader keeps it. The child wraps the body in `catch_unwind` and exits a sentinel on
/// a panic, because a forked harness swallows its own unwinds (LESSONS: "A forked test
/// child swallows its own panics unless you `catch_unwind` them").
fn fork_and_report(report: impl FnOnce() -> i32) -> (sys::Pid, sys::LocalFd, i32) {
    let (rd, wr) = pipe2(0).unwrap();
    let (pid, pidfd) = fork_pidfd().unwrap();
    if pidfd.is_none() {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(report)) {
            Ok(value) => {
                if wr.write_all(&value.to_ne_bytes()).is_err() {
                    sys::exit(1);
                }
                sys::exit(0);
            }
            Err(_) => sys::exit(100),
        }
    }
    drop(wr);
    let mut buf = [0u8; size_of::<i32>()];
    let n = rd.read(&mut buf).unwrap();
    let pidfd = pidfd.unwrap();
    if n != buf.len() {
        let status = pidfd.wait_pidfd().unwrap();
        panic!(
            "child exited with status {} before reporting",
            status.exit_code()
        );
    }
    (pid, pidfd, i32::from_ne_bytes(buf))
}

/// The child-side half, where the fact is measurable: the job's first process takes
/// the group its own pid names, before anything it execs or dispatches. This is the
/// row that kills `replace take_the_job_group with ()` on a quiet host — the pty rows
/// cannot, because the parent-side backstop wins there and hides a no-op'd child.
#[test]
fn the_first_process_of_a_job_takes_its_own_group() {
    let (pid, pidfd, group) = fork_and_report(|| {
        take_the_job_group(true, None);
        ProcessGroup::of_self().unwrap().as_raw()
    });
    assert_eq!(
        group,
        pid.as_raw(),
        "the group is named by the job's first process"
    );
    reaped(pidfd);
}

/// With the mode off the child takes nothing: it keeps the group it was born into,
/// which is the shell's — the shape every `-c` row without job control pins.
#[test]
fn an_uncontrolled_child_keeps_the_group_it_was_born_into() {
    let born = ProcessGroup::of_self().unwrap();
    let (_, pidfd, group) = fork_and_report(|| {
        take_the_job_group(false, None);
        ProcessGroup::of_self().unwrap().as_raw()
    });
    assert_eq!(group, born.as_raw(), "the mode off takes no group");
    reaped(pidfd);
}

/// A later pipeline stage joins the **leader's** group. The leader is forked and
/// reports first, so the group provably exists when the member joins, and it is left
/// unreaped until then — a reaped group answers `EPERM`. Both assertions matter: the
/// first says the leader really took a group of its own, the second that the member
/// landed in it rather than in the one it was born into.
#[test]
fn a_later_stage_joins_the_leaders_group() {
    let born = ProcessGroup::of_self().unwrap();
    let (leader, leader_fd, leader_group) = fork_and_report(|| {
        take_the_job_group(true, None);
        ProcessGroup::of_self().unwrap().as_raw()
    });
    let (_, member_fd, group) = fork_and_report(|| {
        take_the_job_group(true, Some(&sys::Pid::from_raw(leader_group)));
        ProcessGroup::of_self().unwrap().as_raw()
    });
    assert_ne!(
        leader_group,
        born.as_raw(),
        "the leader took a group of its own"
    );
    assert_eq!(
        leader_group,
        leader.as_raw(),
        "named by the leader's own pid"
    );
    assert_eq!(group, leader_group, "the stage joined the leader's group");
    reaped(leader_fd);
    reaped(member_fd);
}

/// The parent-side **backstop**, pinned on its own: the row forks a child that takes no
/// group itself and holds until the parent has made its call, so the only thing that can
/// move it is [`give_the_group`]. The row exists because the backstop is otherwise
/// unobservable — the child-side half creates the group everywhere both halves run, so
/// `replace give_the_group with ()` survives every e2e row and only this one sees it.
#[test]
fn the_backstop_moves_a_child_that_took_no_group() {
    let (hold_rd, hold_wr) = pipe2(0).unwrap();
    let (rep_rd, rep_wr) = pipe2(0).unwrap();
    let (pid, pidfd) = fork_pidfd().unwrap();
    if pidfd.is_none() {
        // The child: hold until the parent has made its call, then report its group.
        drop(hold_wr);
        drop(rep_rd);
        let mut byte = [0u8; 1];
        let _ = hold_rd.read(&mut byte);
        let group = ProcessGroup::of_self().unwrap().as_raw();
        if rep_wr.write_all(&group.to_ne_bytes()).is_err() {
            sys::exit(1);
        }
        sys::exit(0);
    }
    drop(hold_rd);
    drop(rep_wr);
    give_the_group(&ForkCell::new(shell(true)), &pid, &pid);
    drop(hold_wr);
    let mut buf = [0u8; size_of::<i32>()];
    let n = rep_rd.read(&mut buf).unwrap();
    assert_eq!(n, buf.len(), "the child reported {n} bytes");
    assert_eq!(
        i32::from_ne_bytes(buf),
        pid.as_raw(),
        "the parent's call moved the child into its group"
    );
    reaped(pidfd.unwrap());
}
