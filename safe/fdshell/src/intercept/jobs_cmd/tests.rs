use super::*;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::task::Task;
use alloc::string::{String, ToString};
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

/// A job row with everything the rendering reads except the marker.
fn row_at(name: Option<&str>, pid: i32, cmd: &str, launch_seq: u64, terminated: bool) -> JobRow {
    JobRow {
        name: name.map(|n| ShortCStr::from_vec(n.as_bytes().to_vec()).unwrap()),
        pid: sys::Pid::from_raw(pid),
        cmd: ShortCStr::from_vec(cmd.as_bytes().to_vec()).unwrap(),
        launch_seq,
        terminated,
    }
}

/// `jobs -p` and `jobs foo` are rejected until task #676 gives the flags their
/// own arms; the arg the user typed is the §4.2 data exception the variant
/// carries.
#[test]
fn every_argument_is_rejected() {
    let cell = make_cell();
    for arg in ["-p", "-l", "foo"] {
        let cmdline = make_cmdline(b"jobs", &[arg]);
        let report = run_jobs(b"jobs -p", &cmdline, &cell).unwrap_err();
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

/// `+` is the most recent launch, `-` the one before it, whatever table each came
/// from; everything older gets the plain space. Computed over the whole snapshot
/// before any removal, so a three-row listing marks only its last two rows
/// (bash measures the same).
#[test]
fn the_last_two_launches_carry_the_markers() {
    let rows: Vec<JobRow> = vec![
        row_at(None, 1, "echo a", 0, false),
        row_at(Some("n1"), 2, "echo b &>&n1", 1, false),
        row_at(Some("n2"), 3, "echo c &>&n2", 2, false),
    ];
    let markers: Vec<String> = (0..rows.len())
        .map(|index| marker_at(rows.len(), index).to_string())
        .collect();
    assert_eq!(markers, vec![" ", "-", "+"]);
    // One job carries `+`; two are `-` then `+`.
    assert_eq!(marker_at(1, 0), "+");
    assert_eq!(marker_at(2, 0), "-");
    assert_eq!(marker_at(2, 1), "+");
}

/// A named row keeps its name in the job slot; the rendering is the template
/// exactly, single spaces, one character of marker.
#[test]
fn a_named_row_is_the_posix_shape() {
    let row = row_at(Some("job"), 4242, "builtin true &>&job", 0, true);
    assert_eq!(
        render(&row, "+").unwrap(),
        b"[job] + Terminated builtin true &>&job\n".to_vec()
    );
}

/// A nameless row answers with its pid in the job slot — the documented mapping —
/// and the plain-space marker shows as the template's own spacing.
#[test]
fn a_nameless_row_uses_the_pid_slot() {
    let row = row_at(None, 4242, "sleep 0.3", 0, false);
    assert_eq!(
        render(&row, " ").unwrap(),
        b"[4242]   Running sleep 0.3\n".to_vec()
    );
}

/// Report-then-forget: a termination the listing prints leaves the table, and it
/// leaves through the reap, so `wait` and `times` keep seeing one table. The
/// child is left for the listing's own reap (the production order is poll, then
/// reap), and a poll without a reap is what makes its state deterministic here.
#[test]
fn a_reported_termination_is_forgotten() {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    if pidfd_opt.is_none() {
        sys::exit(0);
    }
    let pidfd = pidfd_opt.unwrap();
    let mut fds = [sys::poll::PollFd::new(pidfd.as_raw(), sys::poll::POLLIN)];
    let ready = sys::poll::poll(&mut fds, 5000).unwrap();
    assert_eq!(ready, 1, "the forked child has exited by now");
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.push_anon(Task {
            pidfd,
            capture_fd: None,
            child_pid: pid,
            captures: Vec::new(),
            cmd: ShortCStr::from(c"true &"),
            launch_seq: 0,
        });
    }
    let cmdline = make_cmdline(b"jobs", &[]);
    assert!(run_jobs(b"jobs", &cmdline, &cell).unwrap());
    let state = cell.borrow().unwrap();
    assert!(
        state.jobs.is_empty(),
        "the reported job is gone from the table"
    );
}
