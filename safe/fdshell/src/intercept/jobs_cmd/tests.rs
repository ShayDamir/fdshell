use super::*;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::task::Task;
use alloc::vec;
use alloc::vec::Vec;
use sys::ShortCStr;

/// The `intercept/tests.rs` handler harness, duplicated for this module.
fn make_cmdline(command: &[u8], args: &[&str]) -> CommandLine {
    let args_vec: Vec<ShortCStr> = args
        .iter()
        .map(|s| ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap())
        .collect();
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: ShortCStr::from_vec(command.to_vec()).unwrap(),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args: args_vec,
        args_mask: vec![vec![]; args.len()],
        args_span: vec![vec![]; args.len()],
        args_quoted: vec![false; args.len()],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// One exited child as a `Task` of the nameless table, polled so its state is
/// settled before the listing sees it (the `state/jobs/list/tests.rs` fixture:
/// the tables own real pidfds, and every child is reaped by the end of the test).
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
            child_pid: pid,
            captures: Vec::new(),
            cmd: ShortCStr::from(c"true &"),
            launch_seq: 0,
        },
    )
}

/// Drain the nameless table and reap every task it hands back.
fn drain_and_reap(state: &mut ShellState) {
    for task in state.jobs.drain_anon() {
        task.pidfd.wait_pidfd_rusage().unwrap();
    }
}

/// The words `jobs` rejects: job specs are a non-goal of the epic, and bash's
/// no-ops (`-x`, `--`, the bare `-`) never reach the printing here. bash rejects
/// `foo` (measured) but accepts `%1`, `-x`, `--` and `-` — the divergence README
/// task #677 records. The arg the user typed is the §4.2 data the variant carries;
/// `-p` and `-l` are task #676's own arms, pinned in [`format::parse`]'s tests.
#[test]
fn every_argument_is_rejected() {
    let cell = make_cell();
    for arg in ["foo", "%1", "-x", "--", "-"] {
        let cmdline = make_cmdline(b"jobs", &[arg]);
        let report = run_jobs(b"jobs foo", &cmdline, &cell).unwrap_err();
        assert!(
            matches!(
                report.current_context(),
                CmdError::InvalidArgument { arg: "jobs" }
            ),
            "the arg `{arg}` must be rejected"
        );
    }
}

/// `builtin jobs` is accepted, like `builtin wait` — bash accepts it, and `jobs`
/// shares `wait`'s table. An empty table prints nothing at rc 0 (measured
/// against bash), which is the row this pins.
#[test]
fn builtin_prefix_is_accepted() {
    let mut cmdline = make_cmdline(b"jobs", &[]);
    cmdline.prefix = BuiltinPrefix::Builtin;
    let cell = make_cell();
    assert!(run_jobs(b"builtin jobs", &cmdline, &cell).unwrap());
    let state = cell.borrow().unwrap();
    assert_eq!(state.last_status.exit_code(), 0);
}

/// Report-then-forget: a termination the listing prints leaves the table, and it
/// leaves through the reap, so `wait` and `times` keep seeing one table. The
/// child is left for the listing's own reap (the production order is poll, then
/// reap), and a poll without a reap is what makes its state deterministic here.
#[test]
fn a_reported_termination_is_forgotten() {
    let (_pid, task) = exited_child();
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.push_anon(task);
    }
    let cmdline = make_cmdline(b"jobs", &[]);
    assert!(run_jobs(b"jobs", &cmdline, &cell).unwrap());
    let state = cell.borrow().unwrap();
    assert!(
        state.jobs.is_empty(),
        "the reported job is gone from the table"
    );
}

/// `-l` is a report (the state word is printed), so it reports-then-forgets exactly
/// like the default listing — measured against bash, LESSONS: "Report-then-forget
/// removal must reap" — and the removal goes through the reap, which is why the
/// child's pid is gone by the time the listing is done with it.
#[test]
fn the_pid_column_format_reports_and_forgets() {
    let (pid, task) = exited_child();
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.push_anon(task);
    }
    let cmdline = make_cmdline(b"jobs", &["-l"]);
    assert!(run_jobs(b"jobs -l", &cmdline, &cell).unwrap());
    let state = cell.borrow().unwrap();
    assert!(
        state.jobs.is_empty(),
        "the reported job is gone from the table"
    );
    assert!(
        sys::signal::kill(pid, 0).is_err(),
        "the child was reaped on the way out: pid {pid}"
    );
}

/// `-p` prints pids without reporting a state word, so it consumes nothing: the
/// job is still in the table afterwards, still a live child of this shell, and the
/// test drains and reaps it (bash measures the same non-consumption).
#[test]
fn the_pid_list_reports_nothing_and_keeps_the_job() {
    let (_pid, task) = exited_child();
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.push_anon(task);
    }
    let cmdline = make_cmdline(b"jobs", &["-p"]);
    assert!(run_jobs(b"jobs -p", &cmdline, &cell).unwrap());
    let mut state = cell.borrow_mut().unwrap();
    assert_eq!(
        state.jobs.anon_len(),
        1,
        "the pid list leaves the table alone"
    );
    drain_and_reap(&mut state);
}
