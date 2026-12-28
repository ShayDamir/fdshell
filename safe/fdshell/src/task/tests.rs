#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::state::ShellState;
use alloc::format;
use alloc::vec::Vec;
use sys::ShortCStr;
use sys::siginfo::WaitStatus;

/// Fork a child (exits 0) and register it in the named job table under `name`,
/// with `cmd` as the command line its creation site would have recorded.
fn spawn_task(state: &mut ShellState, name: &[u8], cmd: &ShortCStr) -> sys::Pid {
    let (ret, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(0),
        Some(pidfd) => {
            state.jobs.insert_named(
                ShortCStr::from_vec(name.to_vec()).unwrap(),
                Task {
                    pidfd,
                    capture_fd: None,
                    report_fd: None,
                    child_pid: ret,
                    captures: Vec::new(),
                    cmd: cmd.clone(),
                    launch_seq: 0,
                },
            );
            ret
        }
    }
}

fn pid_arg(pid: sys::Pid) -> ShortCStr {
    ShortCStr::from_vec(format!("{}", pid.as_raw()).into_bytes()).unwrap()
}

#[test]
fn posix_wait_no_tasks_returns_zero() {
    let mut state = ShellState::new();
    let status = posix_wait(&[], &mut state).unwrap();
    assert!(matches!(status, WaitStatus::Exited(0)));
}

#[test]
fn posix_wait_by_pid_reaps_child() {
    let mut state = ShellState::new();
    let pid = spawn_task(&mut state, b"bg", &ShortCStr::from(c"true"));
    let status = posix_wait(&[pid_arg(pid)], &mut state).unwrap();
    assert!(matches!(status, WaitStatus::Exited(0)));
    assert!(state.jobs.is_empty());
}

#[test]
fn posix_wait_no_arg_reaps_all() {
    let mut state = ShellState::new();
    spawn_task(&mut state, b"one", &ShortCStr::from(c"true"));
    spawn_task(&mut state, b"two", &ShortCStr::from(c"true"));
    let status = posix_wait(&[], &mut state).unwrap();
    assert!(matches!(status, WaitStatus::Exited(0)));
    assert!(state.jobs.is_empty());
}

#[test]
fn posix_wait_unknown_pid_not_found() {
    let mut state = ShellState::new();
    let err = posix_wait(&[ShortCStr::from(c"999999")], &mut state)
        .err()
        .unwrap();
    assert!(matches!(err.current_context(), TaskError::NotFound));
}

#[test]
fn posix_wait_non_numeric_bad_pid() {
    let mut state = ShellState::new();
    let err = posix_wait(&[ShortCStr::from(c"abc")], &mut state)
        .err()
        .unwrap();
    assert!(matches!(err.current_context(), TaskError::BadPid { .. }));
}

#[test]
fn posix_wait_by_pid_reaps_only_named() {
    let mut state = ShellState::new();
    let p1 = spawn_task(&mut state, b"one", &ShortCStr::from(c"true"));
    let p2 = spawn_task(&mut state, b"two", &ShortCStr::from(c"true"));
    assert_ne!(p1, p2);
    posix_wait(&[pid_arg(p1)], &mut state).unwrap();
    // Only the named task is reaped; the other remains.
    assert_eq!(state.jobs.named_len(), 1);
    assert!(state.jobs.contains_named(&ShortCStr::from(c"two")));
    // Clean up the remaining task.
    let _ = posix_wait(&[], &mut state).unwrap();
}

/// The `cmd` and the `Jobs`-stamped launch number a creation site records stay
/// with the `Task` on the removal path: the named job reads back through the
/// table and `posix_wait` still reaps the same handle.
#[test]
fn named_job_fields_survive_the_reap_path() {
    let mut state = ShellState::new();
    let pid = spawn_task(&mut state, b"bg", &ShortCStr::from(c"true &>&bg"));
    let stored = state.jobs.get_named(&ShortCStr::from(c"bg")).unwrap();
    assert_eq!(stored.cmd, ShortCStr::from(c"true &>&bg"));
    assert_eq!(stored.launch_seq, 0, "the first launch of a fresh shell");
    let status = posix_wait(&[pid_arg(pid)], &mut state).unwrap();
    assert!(matches!(status, WaitStatus::Exited(0)));
    assert!(state.jobs.is_empty());
}

/// The door the `jobs` listing uses: a task handed back by a removal is reaped
/// here, so the child is a reaped child when the call returns — not a zombie of
/// the shell. `kill(pid, 0)` is the probe: a reaped pid answers `ESRCH`, an
/// unreaped one is still a process, zombie included.
#[test]
fn reap_reported_reaps_the_reported_child() {
    let mut state = ShellState::new();
    let pid = spawn_task(&mut state, b"bg", &ShortCStr::from(c"true &>&bg"));
    let task = state.jobs.remove_named(&ShortCStr::from(c"bg")).unwrap();
    reap_reported(task, &mut state).unwrap();
    assert!(state.jobs.is_empty());
    assert!(
        sys::signal::kill(pid, 0).is_err(),
        "the child was reaped, so its pid is gone: pid {pid}"
    );
}

/// `try_wait` takes the first argument only: the second job stays in the
/// table until its own wait.
#[test]
fn try_wait_takes_the_first_argument_only() {
    let mut state = ShellState::new();
    let first = spawn_task(&mut state, b"first", &ShortCStr::from(c"true"));
    let second = spawn_task(&mut state, b"second", &ShortCStr::from(c"true"));
    let args = [
        ShortCStr::from_vec(b"&first".to_vec()).unwrap(),
        ShortCStr::from_vec(b"&second".to_vec()).unwrap(),
    ];
    let status = try_wait(&args, &mut state).unwrap();
    assert!(matches!(status, WaitStatus::Exited(0)));
    assert_eq!(state.jobs.named_len(), 1, "only the first job was reaped");
    assert!(
        state
            .jobs
            .contains_named(&ShortCStr::from_vec(b"second".to_vec()).unwrap())
    );
    let _ = (first, second);
}

/// An argument without the `&` prefix is a bad argument, not a job name.
#[test]
fn try_wait_rejects_an_argument_without_the_prefix() {
    let mut state = ShellState::new();
    let err = try_wait(&[ShortCStr::from_vec(b"job".to_vec()).unwrap()], &mut state)
        .err()
        .unwrap();
    assert!(matches!(err.current_context(), TaskError::BadArg));
}
