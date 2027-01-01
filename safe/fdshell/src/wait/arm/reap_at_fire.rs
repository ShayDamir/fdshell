// mutants: --include-test fdshell --include-test wait

use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

use crate::error::wait::WaitError;
use crate::state::ShellState;

/// Reap a nameless `&` job at fire time, preloading `$?` like [`reap_task`].
/// No capture commit: `run/async_job.rs` always builds anon tasks with
/// `capture_fd: None` (captured async output is #326's documented divergence).
#[allow(clippy::let_unit_value)] // `let _ =` isolates the accrual as its own gamma site
pub(crate) fn reap_anon(
    pid: sys::Pid,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<WaitError>> {
    let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
    // Nothing reaps between `build` and `dispatch` (single-threaded), so the
    // entry is still there; a miss is an invariant breach, not a user error.
    let task = s.jobs.remove_by_pid(pid).ok_or(WaitError::Never)?;
    let (status, times) = task
        .pidfd
        .wait_pidfd_rusage()
        .change_context(WaitError::Reap)?;
    let _ = s.add_child_times(times);
    s.record_status(status);
    Ok(())
}

/// Reap a background task at fire time, harvesting its captures and preloading
/// `$?` so the arm body reads the child's status bash-style.
#[allow(clippy::let_unit_value)] // `let _ =` isolates the accrual as its own gamma site
pub(crate) fn reap_task(
    name: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<WaitError>> {
    let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
    let task = s
        .jobs
        .remove_named(name)
        .ok_or(WaitError::TaskNotFound { name: name.clone() })?;
    let (status, times) = task
        .pidfd
        .wait_pidfd_rusage()
        .change_context(WaitError::Reap)?;
    let _ = s.add_child_times(times);
    if matches!(status, WaitStatus::Exited(0)) {
        if let Some(report_fd) = task.report_fd {
            crate::state::report::drain_resumed(&report_fd, task.child_pid, &mut s)
                .change_context(WaitError::ArmCapture)?;
        }
        if let Some(capture_fd) = task.capture_fd {
            crate::capture::capture_and_commit(capture_fd, task.child_pid, task.captures, &mut s)
                .change_context(WaitError::ArmCapture)?;
        }
    }
    s.record_status(status);
    Ok(())
}
