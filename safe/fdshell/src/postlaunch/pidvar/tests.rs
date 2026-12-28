#![allow(clippy::unwrap_used)]

use alloc::vec;
use sys::ShortCStr;

use crate::capture::Capture;
use crate::launch::LaunchOutcome;
use crate::state::ShellState;
use sys::{Origin, Position, ScriptText};

fn word(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

/// A pidvar job keeps its captures in the table: the `waitpid &name` reap
/// commits them from the Task, not from the launch.
#[test]
fn a_pidvar_job_keeps_its_captures() {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    if pidfd_opt.is_none() {
        sys::exit(0);
    }
    let pidfd = pidfd_opt.unwrap();
    let (cap, _cap_peer) = sys::net::socketpair_with_passcred().unwrap();
    let (rep, _rep_peer) = sys::net::socketpair_with_passcred().unwrap();
    let cap_raw = cap.as_raw();
    let rep_raw = rep.as_raw();
    let text = ScriptText::new(word(b"true &>&job"), Position::new(1, 1), Origin::Shell);
    let outcome = LaunchOutcome {
        pidfd,
        capture_fd: Some(cap),
        report_fd: Some(rep),
        child_pid: pid,
    };
    let captures = vec![Capture {
        var: word(b"OUT"),
        tag: Some(word(b"openat2")),
        force: false,
        cap: None,
        set_at: Position::new(1, 1),
    }];
    let mut state = ShellState::new();
    let status = super::run(word(b"job"), captures, outcome, &text, &mut state).unwrap();
    assert_eq!(status, sys::siginfo::WaitStatus::Exited(0));
    assert_eq!(state.last_bg_pid, Some(pid));
    let task = state.jobs.remove_named(&word(b"job")).unwrap();
    assert_eq!(task.capture_fd.as_ref().unwrap().as_raw(), cap_raw);
    assert_eq!(task.report_fd.as_ref().unwrap().as_raw(), rep_raw);
    assert_eq!(task.captures.len(), 1);
    let first = task.captures.first().unwrap();
    assert_eq!(first.var.as_bytes().unwrap(), b"OUT");
}
