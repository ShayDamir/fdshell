#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::parse::parse;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ShortCStr};

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn st(b: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

/// Spawn `b` as a nameless job and reap every job the parent recorded,
/// returning the reaped statuses (POSIX `wait` with no operands reaps the
/// named table and the nameless deque; the child is never left running).
fn spawn_and_reap(b: &[u8]) -> Vec<sys::siginfo::WaitStatus> {
    let cell = cell();
    let text = st(b);
    let parsed = parse(&text).unwrap();
    let mut statuses = Vec::new();
    spawn(&parsed, &text, &cell).unwrap();
    let mut state = cell.borrow_mut().unwrap();
    while !state.jobs.is_empty() {
        statuses.push(crate::task::posix_wait(&[], &mut state).unwrap());
    }
    statuses
}

fn exited(st: sys::siginfo::WaitStatus) -> bool {
    matches!(st, sys::siginfo::WaitStatus::Exited(0))
}

/// The parent side: a forked child is recorded as a nameless job (`$!` reports
/// it, `wait` reaps it), the parent's status is 0 and it continues — no
/// `LoopControl`, no foreground execution.
#[test]
fn spawn_records_a_nameless_job_and_continues() {
    let cell = cell();
    let text = st(b"builtin echo hi");
    let parsed = parse(&text).unwrap();
    let control = spawn(&parsed, &text, &cell).unwrap();
    assert!(control.is_none());
    let state = cell.borrow().unwrap();
    assert_eq!(state.jobs.anon_len(), 1);
    assert_eq!(state.last_bg_pid, state.jobs.anon_pids()[0].into());
    assert!(matches!(
        state.last_status,
        sys::siginfo::WaitStatus::Exited(0)
    ));
    drop(state);
    // Hermeticity: the child is reaped in-test.
    let mut state = cell.borrow_mut().unwrap();
    crate::task::posix_wait(&[], &mut state).unwrap();
    assert!(state.jobs.is_empty());
}

/// The child runs the statement through the identical foreground path and
/// `_exit`s with **its** status: a failing statement exits 1, where the
/// parent's own status stayed 0 (the `&` job's status is only visible through
/// `wait <pid>`).
#[test]
fn child_exits_with_the_status_of_its_own_statement() {
    // POSIX: `wait` with no operands reports 0 whatever the child exited with,
    // so the child's own status is read through the pid form.
    for script in [b"builtin false".as_slice(), b"builtin true".as_slice()] {
        let cell = cell();
        let text = st(script);
        let parsed = parse(&text).unwrap();
        spawn(&parsed, &text, &cell).unwrap();
        let mut state = cell.borrow_mut().unwrap();
        let pid = state.jobs.anon_pids()[0];
        let arg = ShortCStr::from_vec(alloc::format!("{}", pid.as_raw()).into_bytes()).unwrap();
        let status = crate::task::posix_wait(&[arg], &mut state).unwrap();
        let code = status.exit_code();
        let want = if script == b"builtin false" { 1 } else { 0 };
        assert_eq!(code, want, "{script:?}");
    }
}

/// A child whose statement fails to launch prints its report and exits 1
/// (the shell's convention for a command error): the parent's record is a
/// job whose pidfd reports 1.
#[test]
fn child_error_path_exits_one() {
    let cell = cell();
    let text = st(b"fdshell_async_missing_command");
    let parsed = parse(&text).unwrap();
    spawn(&parsed, &text, &cell).unwrap();
    let mut state = cell.borrow_mut().unwrap();
    let pid = state.jobs.anon_pids()[0];
    let arg = ShortCStr::from_vec(alloc::format!("{}", pid.as_raw()).into_bytes()).unwrap();
    let status = crate::task::posix_wait(&[arg], &mut state).unwrap();
    assert_eq!(status.exit_code(), 1);
}

/// A loop control written in background (`exit &`, `break &`, `continue &`,
/// `return &`) dies with the child: the parent sees no `LoopControl` and keeps
/// running. The `exit` row (a builtin, so the `Cmd` arm) stays as it was; the
/// three keywords reach `spawn` through `run_parsed`'s arm of task #362. The
/// child's own exit code is read through the **pid** form of `wait` (POSIX
/// no-operand `wait` reports 0 whatever): at the top level the out-of-loop rule
/// (task #99 rule 7) makes a `break`/`continue` child print its report and exit
/// 1, and a `return` child does the same — outside a function frame the raise
/// is its own bail and the report converts (task #771), so the status it would
/// have left never lands; inside a loop the child exits 0 silently.
#[test]
fn loop_control_dies_with_the_child() {
    let exit_cell = cell();
    let text = st(b"exit");
    let parsed = parse(&text).unwrap();
    let control = spawn(&parsed, &text, &exit_cell).unwrap();
    assert!(control.is_none());
    let mut state = exit_cell.borrow_mut().unwrap();
    assert_eq!(state.jobs.anon_len(), 1);
    crate::task::posix_wait(&[], &mut state).unwrap();

    for (script, want) in [
        (b"break".as_slice(), 1),
        (b"continue", 1),
        (b"return", 1),
        (b"return 3", 1),
        (b"for i in 1; do break; done", 0),
    ] {
        let cell = cell();
        let text = st(script);
        let parsed = parse(&text).unwrap();
        let control = spawn(&parsed, &text, &cell).unwrap();
        assert!(
            control.is_none(),
            "{script:?}: no signal reached the parent"
        );
        let mut state = cell.borrow_mut().unwrap();
        assert_eq!(state.jobs.anon_len(), 1, "{script:?}");
        assert!(
            matches!(state.last_status, sys::siginfo::WaitStatus::Exited(0)),
            "{script:?}: the parent continues with the async 0"
        );
        let pid = state.jobs.anon_pids()[0];
        let arg = ShortCStr::from_vec(alloc::format!("{}", pid.as_raw()).into_bytes()).unwrap();
        let status = crate::task::posix_wait(&[arg], &mut state).unwrap();
        assert_eq!(
            status.exit_code(),
            want,
            "{script:?}: the child's own status"
        );
    }
}

/// The child's copy of `ShellState` is discarded: a statement that mutates
/// the shell (`cd`, an assignment run through the `Cmd` path) never reaches
/// the parent, which is what keeps `cd /tmp &` bash-parity.
#[test]
fn child_state_never_reaches_the_parent() {
    let before = std::env::current_dir().unwrap();
    let cell = cell();
    let text = st(b"cd /");
    let parsed = parse(&text).unwrap();
    spawn(&parsed, &text, &cell).unwrap();
    let mut state = cell.borrow_mut().unwrap();
    crate::task::posix_wait(&[], &mut state).unwrap();
    // The parent's own cwd is untouched: the child's `cd` died with the child.
    assert_eq!(std::env::current_dir().unwrap(), before);
}

/// A **here-doc-carrying** statement spawned as a nameless job (task #313):
/// the split hands `spawn` the statement with its body attached, the job record
/// is the one `$!` reports, and `wait` reaps it with the statement's own status
/// — the acceptance phrase "the background job is reaped", pinned at the layer
/// that owns the job table.
#[test]
fn a_heredoc_statement_spawns_a_job_and_is_reaped() {
    let statuses = spawn_and_reap(b"builtin echo hi <<T\nT");
    assert_eq!(statuses.len(), 1, "one job record for one `&`");
    // `WaitStatus` is not `Copy`, so the status is matched through the slice.
    assert!(
        matches!(statuses.first(), Some(sys::siginfo::WaitStatus::Exited(0))),
        "the job exits 0 (its `echo` ran)"
    );
}

/// The plain-`&` creation path records the two things the `jobs` builtin cannot
/// recompute: the statement text it was handed (the splitter already consumed
/// the `&`) as the job's command line, and the launch number `Jobs` stamps —
/// the first stamp of a fresh shell.
#[test]
fn spawn_records_the_command_line_and_launch_seq() {
    let cell = cell();
    let text = st(b"builtin echo hi");
    let parsed = parse(&text).unwrap();
    spawn(&parsed, &text, &cell).unwrap();
    let mut state = cell.borrow_mut().unwrap();
    let mut recorded = state.jobs.drain_anon();
    let job = recorded.pop_front().unwrap();
    assert_eq!(
        job.cmd,
        ShortCStr::from_vec(b"builtin echo hi".to_vec()).unwrap()
    );
    assert_eq!(job.launch_seq, 0, "the first launch of a fresh shell");
    // Hermeticity: the child is reaped in-test, and it is the same job the
    // fields were read from.
    let (status, _) = job.pidfd.wait_pidfd_rusage().unwrap();
    assert!(exited(status));
    assert!(recorded.is_empty());
}

/// The cond-list wrap (`run_cond_list`'s background arm, task #716): the whole
/// list is **one** nameless job — `$!` reports it, the parent continues with the
/// async 0, and the recorded command text is the list's (bash shows the list,
/// where the retired per-part rule showed its last part). The child is reaped
/// in-test.
#[test]
fn spawn_list_records_one_job_for_the_whole_list() {
    let cell = cell();
    let text = st(b"builtin true && builtin true");
    let bodies: Vec<Vec<u8>> = Vec::new();
    let control = spawn_list(&text, &bodies, &cell).unwrap();
    assert!(control.is_none());
    let mut state = cell.borrow_mut().unwrap();
    assert_eq!(state.jobs.anon_len(), 1);
    assert_eq!(state.last_bg_pid, state.jobs.anon_pids()[0].into());
    assert!(matches!(
        state.last_status,
        sys::siginfo::WaitStatus::Exited(0)
    ));
    let mut recorded = state.jobs.drain_anon();
    let job = recorded.pop_front().unwrap();
    assert_eq!(
        job.cmd,
        ShortCStr::from_vec(b"builtin true && builtin true".to_vec()).unwrap()
    );
    let (status, _) = job.pidfd.wait_pidfd_rusage().unwrap();
    assert!(exited(status));
    assert!(recorded.is_empty());
}

/// A fatal expansion in a backgrounded group dies with the child (task
/// #798): the group is the one `spawn` shape (not `spawn_list`), so the
/// child runs it through `run_and_exit`, which must not print the
/// already-reported `FatalExpansion` frame a second time. The capture
/// forks, so the async child's stderr lands in the pipe.
#[test]
fn a_fatal_expansion_in_a_backgrounded_group_prints_once() {
    let err = crate::tests::run::capture_stderr(|| {
        let cell = cell();
        crate::run::run_one(&st(b"set -u"), &cell, false).unwrap();
        crate::run::run_one(&st(b"{ echo $undef; echo inner; } &"), &cell, false).unwrap();
        let mut state = cell.borrow_mut().unwrap();
        while !state.jobs.is_empty() {
            crate::task::posix_wait(&[], &mut state).unwrap();
        }
    });
    let text = core::str::from_utf8(&err).unwrap();
    assert_eq!(
        text.matches("unbound variable").count(),
        1,
        "the fatal frame must not print a second time: {text:?}"
    );
    assert!(
        !text.contains("already reported once"),
        "the fatal frame must not print a second time: {text:?}"
    );
}

/// The child runs **every** part of the list, in order, and `_exit`s with the
/// list's own status (task #716): the short-circuited failure is the child's to
/// carry, and the parent's status stays the async 0 — the job's status is read
/// through the pid form (POSIX no-operand `wait` reports 0 whatever).
#[test]
fn spawn_list_child_exits_with_the_status_of_its_own_list() {
    for (script, want) in [
        (b"builtin false && builtin true".as_slice(), 1),
        (b"builtin true && builtin true".as_slice(), 0),
    ] {
        let cell = cell();
        let text = st(script);
        let bodies: Vec<Vec<u8>> = Vec::new();
        spawn_list(&text, &bodies, &cell).unwrap();
        let mut state = cell.borrow_mut().unwrap();
        let pid = state.jobs.anon_pids()[0];
        let arg = ShortCStr::from_vec(alloc::format!("{}", pid.as_raw()).into_bytes()).unwrap();
        let status = crate::task::posix_wait(&[arg], &mut state).unwrap();
        assert_eq!(status.exit_code(), want, "{script:?}");
    }
}

/// The `set --max-jobs` cap gates **pre-fork**: at the cap, `spawn` refuses
/// and records nothing — no child was ever forked — the statement converts
/// to status 1 and the shell carries on.
#[test]
fn spawn_at_the_job_cap_is_refused_before_forking() {
    let cell = cell();
    cell.borrow_mut().unwrap().set_max_jobs(0);
    let text = st(b"builtin true");
    let parsed = parse(&text).unwrap();
    let control = spawn(&parsed, &text, &cell).unwrap();
    assert!(control.is_none());
    let state = cell.borrow().unwrap();
    assert!(state.jobs.is_empty());
    assert_eq!(state.last_status, sys::siginfo::WaitStatus::Exited(1));
}
