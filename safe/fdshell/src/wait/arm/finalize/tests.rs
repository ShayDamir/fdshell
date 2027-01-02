#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::loop_control::LoopControl;
use crate::state::{FdVar, ShellState};
use crate::wait::pending::PendingArm;
use crate::wait::round::ReleaseKey;

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// Register a pending arm over `pidfd`; the capture socket is a throwaway
/// socketpair whose other end is already gone.
fn register(
    cell: &ForkCell<ShellState>,
    pidfd: sys::LocalFd,
    child_pid: sys::Pid,
    release: ReleaseKey,
    finished: bool,
) {
    let (control, _ctrl_wr) = sys::pipe::pipe2(0).unwrap();
    drop(_ctrl_wr);
    register_with_control(cell, pidfd, child_pid, control, release, finished);
}

fn register_with_control(
    cell: &ForkCell<ShellState>,
    pidfd: sys::LocalFd,
    child_pid: sys::Pid,
    control: sys::LocalFd,
    release: ReleaseKey,
    finished: bool,
) {
    let (_, parent_end) = sys::net::socketpair_with_passcred().unwrap();
    let mut s = cell.borrow_mut().unwrap();
    s.pending_arms.push(PendingArm {
        pidfd,
        child_pid,
        parent_end,
        control,
        captures: Vec::new(),
        release,
        finished,
        raw: None,
    });
}

/// Fork a child that exits at once with `code`.
fn fork_exiting(code: i32) -> (sys::Pid, sys::LocalFd) {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(code),
        Some(pidfd) => (pid, pidfd),
    }
}

/// Fork a child that writes `control`'s frame to `wr` (the control pipe's
/// write end) then exits 0; the parent keeps the read end.
fn fork_writing_control(wr: sys::LocalFd, control: LoopControl) -> (sys::Pid, sys::LocalFd) {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            super::super::control::write(&wr, &control);
            sys::exit(0);
        }
        Some(pidfd) => (pid, pidfd),
    }
}

/// Fork a child that exits 0 after a short sleep, so a first finalize sees
/// it still running.
fn fork_sleeping() -> (sys::Pid, sys::LocalFd) {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            std::thread::sleep(std::time::Duration::from_millis(150));
            sys::exit(0);
        }
        Some(pidfd) => (pid, pidfd),
    }
}

/// Finalize until the child is reaped (its exit is not yet visible when the
/// parent polls), or fail after a bounded spin.
fn finalize_until(
    cell: &ForkCell<ShellState>,
    raw: i32,
) -> (Option<i32>, Option<crate::loop_control::LoopControl>) {
    for _ in 0..200 {
        let (code, control) = super::finalize_pending(raw, cell).unwrap();
        if code.is_some() {
            return (code, control);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("arm was not reaped");
}

#[test]
fn finalize_on_an_unknown_raw_is_never() {
    let cell = make_cell();
    let err = super::finalize_pending(12345, &cell).unwrap_err();
    assert!(matches!(
        *err.current_context(),
        crate::error::wait::WaitError::Never
    ));
}

#[test]
fn finalize_reaps_an_exited_arm_and_returns_its_status() {
    let cell = make_cell();
    let (pid, pidfd) = fork_exiting(3);
    let raw = pidfd.as_raw();
    register(&cell, pidfd, pid, ReleaseKey::None, false);
    assert_eq!(finalize_until(&cell, raw), (Some(3), None));
    assert!(cell.borrow().unwrap().pending_arms.is_empty());
}

#[test]
fn finalize_retains_a_running_arm_until_it_exits() {
    let cell = make_cell();
    let (pid, pidfd) = fork_sleeping();
    let raw = pidfd.as_raw();
    register(&cell, pidfd, pid, ReleaseKey::None, false);
    assert_eq!(super::finalize_pending(raw, &cell).unwrap(), (None, None));
    assert_eq!(cell.borrow().unwrap().pending_arms.len(), 1);
    assert_eq!(finalize_until(&cell, raw), (Some(0), None));
    assert!(cell.borrow().unwrap().pending_arms.is_empty());
}

#[test]
fn finalize_drops_a_child_already_reaped_elsewhere() {
    let cell = make_cell();
    let (pid, pidfd) = fork_exiting(0);
    let raw = pidfd.as_raw();
    let _ = pidfd.wait_pidfd().unwrap();
    register(&cell, pidfd, pid, ReleaseKey::None, false);
    assert_eq!(super::finalize_pending(raw, &cell).unwrap(), (None, None));
    assert!(cell.borrow().unwrap().pending_arms.is_empty());
}

#[test]
fn finalize_retains_and_errors_on_a_non_pidfd() {
    let cell = make_cell();
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    let raw = rd.as_raw();
    register(&cell, rd, sys::Pid::from_raw(0), ReleaseKey::None, false);
    let err = super::finalize_pending(raw, &cell).unwrap_err();
    assert!(matches!(
        *err.current_context(),
        crate::error::wait::WaitError::Reap
    ));
    assert_eq!(cell.borrow().unwrap().pending_arms.len(), 1);
}

fn insert_rd(cell: &ForkCell<ShellState>, name: &ShortCStr, fd: sys::LocalFd) {
    let mut s = cell.borrow_mut().unwrap();
    s.fds.insert(
        name.clone(),
        FdVar {
            fd,
            trace: sys::Trace::boundary(sys::Origin::Shell),
        },
    );
}

#[test]
fn finalize_keeps_a_zero_exit_and_releases_a_finished_one() {
    let cell = make_cell();
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    insert_rd(&cell, &ShortCStr::from(c"conn"), rd);
    let (pid, pidfd) = fork_exiting(0);
    let raw = pidfd.as_raw();
    register(
        &cell,
        pidfd,
        pid,
        ReleaseKey::Var(ShortCStr::from(c"conn")),
        false,
    );
    assert_eq!(finalize_until(&cell, raw), (Some(0), None));
    assert!(
        cell.borrow()
            .unwrap()
            .fds
            .contains_key(&ShortCStr::from(c"conn"))
    );
    let (pid, pidfd) = fork_exiting(0);
    let raw = pidfd.as_raw();
    register(
        &cell,
        pidfd,
        pid,
        ReleaseKey::Var(ShortCStr::from(c"conn")),
        true,
    );
    assert_eq!(finalize_until(&cell, raw), (Some(0), None));
    assert!(
        !cell
            .borrow()
            .unwrap()
            .fds
            .contains_key(&ShortCStr::from(c"conn"))
    );
}

#[test]
fn finalize_releases_on_a_nonzero_exit() {
    let cell = make_cell();
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    insert_rd(&cell, &ShortCStr::from(c"conn"), rd);
    let (pid, pidfd) = fork_exiting(1);
    let raw = pidfd.as_raw();
    register(
        &cell,
        pidfd,
        pid,
        ReleaseKey::Var(ShortCStr::from(c"conn")),
        false,
    );
    assert_eq!(finalize_until(&cell, raw), (Some(1), None));
    assert!(
        !cell
            .borrow()
            .unwrap()
            .fds
            .contains_key(&ShortCStr::from(c"conn"))
    );
}

#[test]
fn finalize_gate_retains_the_arm_in_a_forked_child() {
    let cell = make_cell();
    let (pid, pidfd) = fork_exiting(0);
    let raw = pidfd.as_raw();
    register(&cell, pidfd, pid, ReleaseKey::None, false);
    {
        let mut s = cell.borrow_mut().unwrap();
        s.shell_pid = sys::Pid::from_raw(s.shell_pid.as_raw() + 1);
    }
    assert_eq!(super::finalize_pending(raw, &cell).unwrap(), (None, None));
    assert_eq!(cell.borrow().unwrap().pending_arms.len(), 1);
    {
        let mut s = cell.borrow_mut().unwrap();
        s.shell_pid = sys::Pid::from_raw(s.shell_pid.as_raw() - 1);
    }
    assert_eq!(finalize_until(&cell, raw), (Some(0), None));
}

#[test]
fn finalize_returns_the_child_control_and_keeps_a_zero_exit() {
    let cell = make_cell();
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    insert_rd(&cell, &ShortCStr::from(c"conn"), rd);
    let (control_rd, control_wr) = sys::pipe::pipe2(0).unwrap();
    let (pid, pidfd) = fork_writing_control(control_wr, LoopControl::Break(1));
    let raw = pidfd.as_raw();
    register_with_control(
        &cell,
        pidfd,
        pid,
        control_rd,
        ReleaseKey::Var(ShortCStr::from(c"conn")),
        false,
    );
    assert_eq!(
        finalize_until(&cell, raw),
        (Some(0), Some(LoopControl::Break(1)))
    );
    // Exit 0 keeps the fd even though a control frame rode along.
    assert!(
        cell.borrow()
            .unwrap()
            .fds
            .contains_key(&ShortCStr::from(c"conn"))
    );
}

#[test]
fn finalize_returns_continue_from_the_child() {
    let cell = make_cell();
    let (control_rd, control_wr) = sys::pipe::pipe2(0).unwrap();
    let (pid, pidfd) = fork_writing_control(control_wr, LoopControl::Continue(3));
    let raw = pidfd.as_raw();
    register_with_control(&cell, pidfd, pid, control_rd, ReleaseKey::None, false);
    assert_eq!(
        finalize_until(&cell, raw),
        (Some(0), Some(LoopControl::Continue(3)))
    );
}
