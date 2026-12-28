#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;

/// A live child (exits 0) as a `Task` — the `state/jobs/tests.rs` fixture: the
/// tables own real pidfds, so a listing test forks its own children and reaps
/// every one of them (hermetic: no child outlives the test).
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

/// A child that stays alive until the parent lets it go: it blocks on a read of
/// `rd`, so the parent's zero-timeout poll has a deterministic answer. The
/// parent keeps the write end and releases by writing to it.
fn blocked_task(rd: &sys::LocalFd) -> Task {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            let mut byte = [0u8; 1];
            let _ = rd.read(&mut byte);
            sys::exit(0);
        }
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

/// Reap every task of a drained table (each entry owns a live child).
fn reap(tasks: impl IntoIterator<Item = Task>) {
    for task in tasks {
        let _ = task.pidfd.wait_pidfd_rusage();
    }
}

/// The launch order is one sequence across **both** tables, so the listing is
/// that order whatever the `HashMap` iteration does to it; `cmd` comes back
/// exactly as the creation site recorded it (the named site keeps its redirect).
/// No state is asserted here — these children race to exit — the order is the
/// rule this row pins.
#[test]
fn list_sorts_both_tables_by_launch_order() {
    let mut jobs = Jobs::new();
    let mut anon_first = child_task();
    anon_first.cmd = ShortCStr::from(c"echo a");
    let anon_last = child_task();
    let mut named = child_task();
    named.cmd = ShortCStr::from(c"echo b &>&job");
    let (pa0, pa2, pn1) = (anon_first.child_pid, anon_last.child_pid, named.child_pid);
    jobs.push_anon(anon_first);
    jobs.insert_named(ShortCStr::from(c"job"), named);
    jobs.push_anon(anon_last);
    let rows = jobs.list().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!((rows[0].pid, rows[0].name.as_ref()), (pa0, None));
    assert_eq!(rows[0].cmd, ShortCStr::from(c"echo a"));
    assert_eq!(
        (rows[1].pid, rows[1].name.as_ref()),
        (pn1, Some(&ShortCStr::from(c"job")))
    );
    assert_eq!(rows[1].cmd, ShortCStr::from(c"echo b &>&job"));
    assert_eq!((rows[2].pid, rows[2].name.as_ref()), (pa2, None));
    reap(jobs.drain_anon());
    reap(jobs.drain_named());
}

/// An exited child reads as terminated: its pidfd is readable, and it stays
/// readable after the reap (measured probe, task #675), so this row reaps first
/// and only then lists — the deterministic direction.
#[test]
fn an_exited_child_lists_as_terminated() {
    let mut jobs = Jobs::new();
    let task = child_task();
    let pid = task.child_pid;
    let _ = task.pidfd.wait_pidfd_rusage().unwrap();
    jobs.push_anon(task);
    let rows = jobs.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].pid, pid);
    assert_eq!(
        rows[0].state,
        JobState::Terminated,
        "a readable pidfd means the process exited"
    );
    reap(jobs.drain_anon());
}

/// A child that is alive at list time reads as not-terminated: the zero-timeout
/// poll answers without waiting, so the listing never blocks on a job.
#[test]
fn a_live_child_lists_as_running() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let mut jobs = Jobs::new();
    let task = blocked_task(&rd);
    let pid = task.child_pid;
    jobs.push_anon(task);
    let rows = jobs.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].pid, pid);
    assert_eq!(
        rows[0].state,
        JobState::Running,
        "the child is blocked on the pipe, not exited"
    );
    wr.write_all(b"go").unwrap();
    reap(jobs.drain_anon());
}

/// A stopped child lists as stopped — the stop-aware probe's answer — and the **next**
/// listing lists it as running: reading a change consumes it (pinned by
/// `unsafe/sys/tests/kill.rs`), so this layer does not remember it. bash remembers and
/// answers `Stopped` twice; README records the divergence. The stop lands asynchronously,
/// so the first listing that answers `Stopped` is the event, bounded so a lost report fails
/// the row instead of hanging it (LESSONS), and no signalfd is opened for the notice: a
/// second one in the process would take the signal first (the mask is process-wide).
#[test]
fn a_stopped_child_lists_as_stopped_until_the_change_is_read() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let task = blocked_task(&rd);
    let pid = task.child_pid;
    let mut jobs = Jobs::new();
    jobs.push_anon(task);
    sys::signal::kill(pid, sys::signalfd::SIGSTOP).unwrap();
    let mut reported = None;
    for _ in 0..40 {
        let rows = jobs.list().unwrap();
        if rows.first().unwrap().state == JobState::Stopped {
            reported = Some(rows);
            break;
        }
        // No descriptors to wait on: an empty poll with a timeout is the yield.
        sys::poll::poll(&mut [], 50).unwrap();
    }
    assert!(reported.is_some(), "the stop was never reported");
    let rows = jobs.list().unwrap();
    assert_eq!(
        rows.first().unwrap().state,
        JobState::Running,
        "the listing that reported the stop consumed the change"
    );
    sys::signal::kill(pid, sys::signalfd::SIGCONT).unwrap();
    wr.write_all(b"go").unwrap();
    reap(jobs.drain_anon());
}
