#![allow(clippy::unwrap_used)]

use alloc::vec;
use sys::ShortCStr;

use crate::capture::Capture;
use crate::state::ShellState;
use crate::task::Task;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

fn word(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

fn capture() -> Capture {
    Capture {
        var: word(b"OUT"),
        tag: Some(word(b"openat2")),
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }
}

/// A named job reaped on a clean exit commits its captures.
#[test]
fn reap_task_commits_captures_on_a_clean_exit() {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    if pidfd_opt.is_none() {
        sys::exit(0);
    }
    let pidfd = pidfd_opt.unwrap();
    sys::shellfd::set_capture_active(true);
    let (shell, receiver) = sys::net::socketpair_with_passcred().unwrap();
    shell.export().unwrap();
    let shell_sock = shell.try_clone().unwrap();
    drop(shell);
    let (test_a, test_b) = sys::net::socketpair().unwrap();
    test_a.verify().unwrap();
    test_b.verify().unwrap();
    shell_sock.send_fd(&test_a, c"openat2").unwrap();
    drop(test_a);
    drop(test_b);
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.insert_named(
            word(b"job"),
            Task {
                pidfd,
                capture_fd: Some(receiver),
                report_fd: None,
                child_pid: pid,
                captures: vec![capture()],
                cmd: word(b"true"),
                launch_seq: 0,
            },
        );
    }
    super::reap_task(&word(b"job"), &cell).unwrap();
    let state = cell.borrow().unwrap();
    assert_eq!(state.last_status, WaitStatus::Exited(0));
    assert!(
        state.fds.contains_key(&word(b"OUT")),
        "the clean exit's capture committed"
    );
}

/// A named job reaped on a non-zero exit commits nothing: the capture
/// channel stays unread.
#[test]
fn reap_task_commits_nothing_on_a_nonzero_exit() {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    if pidfd_opt.is_none() {
        sys::exit(1);
    }
    let pidfd = pidfd_opt.unwrap();
    sys::shellfd::set_capture_active(true);
    let (shell, receiver) = sys::net::socketpair_with_passcred().unwrap();
    shell.export().unwrap();
    let shell_sock = shell.try_clone().unwrap();
    drop(shell);
    let (test_a, test_b) = sys::net::socketpair().unwrap();
    test_a.verify().unwrap();
    test_b.verify().unwrap();
    shell_sock.send_fd(&test_a, c"openat2").unwrap();
    drop(test_a);
    drop(test_b);
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.jobs.insert_named(
            word(b"job"),
            Task {
                pidfd,
                capture_fd: Some(receiver),
                report_fd: None,
                child_pid: pid,
                captures: vec![capture()],
                cmd: word(b"true"),
                launch_seq: 0,
            },
        );
    }
    super::reap_task(&word(b"job"), &cell).unwrap();
    let state = cell.borrow().unwrap();
    assert_eq!(state.last_status, WaitStatus::Exited(1));
    assert!(
        !state.fds.contains_key(&word(b"OUT")),
        "a non-zero exit commits no capture"
    );
}

/// A body that fails to parse prints the report and still exits with the
/// shell's (unchanged) status, without writing a control frame.
#[test]
fn child_main_reports_a_parse_error_and_exits_with_status() {
    let (_parent_end, child_end) = sys::net::socketpair_with_passcred().unwrap();
    let (_control_rd, control_wr) = sys::pipe::pipe2(0).unwrap();
    let cell = ForkCell::new(ShellState::new());
    let arm = crate::parse::wait_block::WaitArm {
        pattern: crate::parse::wait_block::WaitPattern::Readable(
            crate::parse::wait_block::FdRef::Var(word(b"rd")),
        ),
        captures: vec![],
        body: sys::ScriptText::new(
            word(b"if test fi"),
            sys::Position::new(1, 1),
            sys::Origin::Shell,
        ),
    };
    let code = super::reap::child_main(&arm, None, child_end, control_wr, &cell).unwrap();
    assert_eq!(code, 0);
    drop(_parent_end);
    drop(_control_rd);
}
