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
            report_fd: None,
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

/// The words `jobs` rejects: bash's no-ops (`-x`, `--`, the bare `-`) never reach
/// the printing here. bash rejects `foo` (measured) but accepts the rest — the
/// divergence family README task #677 records. A `%…` word left this list with
/// task #678: it is a job ID, resolved by `state/jobs/spec.rs`. The arg the user
/// typed is the §4.2 data the variant carries; `-p` and `-l` are task #676's own
/// arms, pinned in [`format::words::parse`]'s tests.
#[test]
fn every_argument_is_rejected() {
    let cell = make_cell();
    for arg in ["foo", "-x", "--", "-"] {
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
    assert!(run_jobs(b"builtin jobs", &cmdline, &cell).is_ok());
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
    assert!(run_jobs(b"jobs", &cmdline, &cell).is_ok());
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
    assert!(run_jobs(b"jobs -l", &cmdline, &cell).is_ok());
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
    assert!(run_jobs(b"jobs -p", &cmdline, &cell).is_ok());
    let mut state = cell.borrow_mut().unwrap();
    assert_eq!(
        state.jobs.anon_len(),
        1,
        "the pid list leaves the table alone"
    );
    drain_and_reap(&mut state);
}

/// A job_id operand goes through the very same consumption rule as the plain
/// listing it selects: the report format printed the termination, so the job is
/// gone from the table and the removal went through the reap (LESSONS:
/// "Report-then-forget removal must reap"). bash measures the same through
/// `jobs %1` — the row, then silence.
#[test]
fn a_report_operand_forgets_and_reaps_what_it_prints() {
    let (pid, task) = exited_child();
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.push_anon(task);
    }
    let cmdline = make_cmdline(b"jobs", &["%1"]);
    assert!(run_jobs(b"jobs %1", &cmdline, &cell).is_ok());
    let state = cell.borrow().unwrap();
    assert!(
        state.jobs.is_empty(),
        "the printed job is gone from the table"
    );
    assert!(
        sys::signal::kill(pid, 0).is_err(),
        "the child was reaped on the way out: pid {pid}"
    );
}

/// And the pid list keeps its operand's job for exactly the reason it keeps every
/// other job: it reports no state word, so it forgets nothing — the flag shape,
/// not the operand, decides consumption (measured against bash).
#[test]
fn a_pid_list_operand_keeps_the_job() {
    let (_pid, task) = exited_child();
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.push_anon(task);
    }
    let cmdline = make_cmdline(b"jobs", &["-p", "%1"]);
    assert!(run_jobs(b"jobs -p %1", &cmdline, &cell).is_ok());
    let mut state = cell.borrow_mut().unwrap();
    assert_eq!(
        state.jobs.anon_len(),
        1,
        "the pid list leaves the table alone"
    );
    drain_and_reap(&mut state);
}

/// A word the resolver answers nothing for is the user's error, and it is the
/// word's own — `%9` is a job ID (a number nothing was launched as), so it is not
/// the rejection of the [`every_argument_is_rejected`] family but the no-such-job
/// error, carrying the command name and the word as typed (§4.2 data). bash is at
/// the same rc here (measured); it prints its own no-such-job line, and its message
/// goes to stderr.
#[test]
fn an_operand_that_reaches_nothing_is_the_users_error() {
    let cell = make_cell();
    for arg in ["%9", "%0", "%sleep"] {
        let cmdline = make_cmdline(b"jobs", &[arg]);
        let report = run_jobs(b"jobs %9", &cmdline, &cell).unwrap_err();
        assert!(
            matches!(
                report.current_context(),
                CmdError::NoSuchJob("jobs", typed) if typed.eq_bytes(arg.as_bytes())
            ),
            "the arg `{arg}` is a job ID that reaches nothing: {report:?}"
        );
    }
}

/// And an ambiguous one is the other user error, at the same rc: two matches for
/// one word (bash says two lines and one rc — fdshell says one actionable line,
/// README task #678 records the divergence). The fixture's two children carry the
/// same stored command, so `%true` is the word with two matches.
#[test]
fn an_operand_with_two_matches_is_the_other_users_error() {
    let (_pid_a, task_a) = exited_child();
    let (_pid_b, task_b) = exited_child();
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.push_anon(task_a);
        state.jobs.push_anon(task_b);
    }
    let cmdline = make_cmdline(b"jobs", &["%true"]);
    let report = run_jobs(b"jobs %true", &cmdline, &cell).unwrap_err();
    assert!(
        matches!(
            report.current_context(),
            CmdError::AmbiguousJobSpec("jobs", typed) if typed.eq_bytes(b"%true")
        ),
        "{report:?}"
    );
    let mut state = cell.borrow_mut().unwrap();
    drain_and_reap(&mut state);
}
