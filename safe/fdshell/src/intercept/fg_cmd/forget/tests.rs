#![allow(clippy::unwrap_used)]

use super::*;
use crate::capture::Capture;
use crate::task::Task;
use alloc::vec;
use alloc::vec::Vec;
use sys::ShortCStr;
use sys::net::socketpair;

fn word(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

fn pos() -> sys::Position {
    sys::Position::new(1, 1)
}

fn self_pid() -> sys::Pid {
    sys::Pid::from_raw(std::process::id() as i32)
}

/// One exited child as a `Task`, polled so its state is settled before anything
/// sees it (the `intercept/jobs_cmd/tests.rs` fixture, same shape): the wait
/// `fg` runs consumes the child **before** the removal, so the tests reap
/// through the pidfd here and hand the real answer to `forget`.
fn exited_child() -> (sys::Pid, Task) {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    if pidfd_opt.is_none() {
        sys::exit(0);
    }
    let pidfd = pidfd_opt.unwrap();
    let mut fds = [sys::poll::PollFd::new(pidfd.as_raw(), sys::poll::POLLIN)];
    let ready = sys::poll::poll(&mut fds, 5000).unwrap();
    assert_eq!(ready, 1, "the forked child has exited by now");
    (
        pid,
        Task {
            pidfd,
            capture_fd: None,
            report_fd: None,
            child_pid: pid,
            captures: Vec::new(),
            cmd: ShortCStr::from(c"sleep 0.5 &"),
            launch_seq: 0,
        },
    )
}

/// A named `&>&job` task whose capture channel already carries one fd, the
/// `capture/tests.rs` socketpair mechanism run by this process itself.
fn named_job_with_a_capture() -> Task {
    sys::shellfd::set_capture_active(true);
    let (shell, receiver) = socketpair().unwrap();
    shell.export().unwrap();
    let (fd, _peer) = socketpair().unwrap();
    shell.send_fd(&fd, c"openat2").unwrap();
    let (pidfd, _peer) = socketpair().unwrap();
    Task {
        pidfd,
        capture_fd: Some(receiver),
        report_fd: None,
        child_pid: self_pid(),
        captures: vec![Capture {
            var: word("OUT"),
            tag: Some(word("openat2")),
            force: false,
            cap: None,
            set_at: pos(),
        }],
        cmd: word("true &>&job"),
        launch_seq: 0,
    }
}

/// The removal after `fg`'s own wait, for the nameless table: the row is gone
/// from the tables, and the removal reaped **nothing** — the wait took the
/// child first, so the child is already gone when the removal runs.
#[test]
fn a_forgotten_anon_job_is_gone_from_the_table() {
    let (pid, task) = exited_child();
    let (status, times) = task.pidfd.wait_pidfd_rusage().unwrap();
    assert_eq!(status, WaitStatus::Exited(0));
    let mut state = ShellState::new();
    state.jobs.push_anon(task);
    let rows = state.jobs.list().unwrap();
    let row = rows.first().unwrap();
    forget(row, &mut state, &status, times).unwrap();
    assert!(
        state.jobs.is_empty(),
        "the waited-for job is gone from both tables"
    );
    assert!(
        sys::signal::kill(pid, 0).is_err(),
        "the wait took the child, the removal reaped nothing: pid {pid}"
    );
}

/// The same for the named table, through the name half of the removal shape
/// (the `&>&job` naming shape the listing pins).
#[test]
fn a_forgotten_named_job_is_gone_from_the_table() {
    let (_pid, task) = exited_child();
    let (status, times) = task.pidfd.wait_pidfd_rusage().unwrap();
    assert_eq!(status, WaitStatus::Exited(0));
    let mut state = ShellState::new();
    state.jobs.insert_named(word("job"), task);
    let rows = state.jobs.list().unwrap();
    let row = rows.first().unwrap();
    forget(row, &mut state, &status, times).unwrap();
    assert_eq!(
        state.jobs.named_len(),
        0,
        "XCU removes the job's pid from the list known in the shell"
    );
    assert!(state.jobs.is_empty());
}

/// The clean exit's capture-commit runs after the removal: the job the resolver
/// picked is gone from the table, and the fd its capture channel carried has
/// been committed to state on the way out.
#[test]
fn the_capture_commit_of_a_named_job_runs_after_fgs_wait() {
    let mut state = ShellState::new();
    let task = named_job_with_a_capture();
    state.jobs.insert_named(word("job"), task);
    let rows = state.jobs.list().unwrap();
    let row = rows.first().unwrap();
    let times = CpuTimes { utime: 0, stime: 0 };
    forget(row, &mut state, &WaitStatus::Exited(0), times).unwrap();
    assert!(state.jobs.is_empty(), "the removal happens first");
    assert!(
        state.fds.get(&word("OUT")).is_some(),
        "the clean exit's capture-commit ran on the way out"
    );
}

/// And the commit stays the clean exit's own gate (the reap's rule at `fg`'s
/// granularity): the removal happens whatever the termination's status is, but
/// a killed job's capture channel commits nothing.
#[test]
fn a_termination_on_a_signal_commits_no_capture() {
    let mut state = ShellState::new();
    let task = named_job_with_a_capture();
    state.jobs.insert_named(word("job"), task);
    let rows = state.jobs.list().unwrap();
    let row = rows.first().unwrap();
    let times = CpuTimes { utime: 0, stime: 0 };
    forget(
        row,
        &mut state,
        &WaitStatus::Signaled(sys::signal::SIGKILL),
        times,
    )
    .unwrap();
    assert!(
        state.jobs.is_empty(),
        "the removal happens whatever the status is"
    );
    assert!(
        state.fds.get(&word("OUT")).is_none(),
        "the capture-commit belongs to the clean exit alone"
    );
}
