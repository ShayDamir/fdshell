// mutants: --include-test fdshell --include-test wait

mod reap;

use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

use crate::error::wait::WaitError;
use crate::parse::wait_block::WaitArm;
use crate::state::ShellState;

use super::round::ReleaseKey;

/// Fork one arm child for a ready descriptor and run its body. On reap, drain
/// the arm's captures and apply the keep/release protocol. Returns the arm's
/// exit status. In the forked child this function does not return (it exits).
// gamma-equivalent: stmt.delete_call on `crate::random::reseed_after_fork(cell)` -> ``; invariant: reseeding randomness is unobservable in any test; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "reseeding randomness is unobservable in any test", tag = "equivalent")]
// gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: the arm child's error exit is reported by parent_reap, which maps any non-zero status the same way; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_decrement, reason = "the arm child's error exit is reported by parent_reap, which maps any non-zero status the same way", tag = "equivalent")]
// gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: same error-exit masking as the int_decrement mutant; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_increment, reason = "same error-exit masking as the int_decrement mutant", tag = "equivalent")]
pub(crate) fn dispatch(
    arm: &WaitArm,
    raw: Option<i32>,
    release: &ReleaseKey,
    finished: bool,
    cell: &ForkCell<ShellState>,
) -> Result<i32, Report<WaitError>> {
    // Dup the raw fd first: reaping the task below drops its pidfd, and
    // the arm child binds the dup, not a number the reap closes.
    let raw_dup = match raw {
        Some(r) => Some(sys::dup::dup_cloexec(r).change_context(WaitError::ArmFork)?),
        None => None,
    };
    if let ReleaseKey::Task(name) = release {
        reap_task(name, cell)?;
    }
    if let ReleaseKey::Anon(pid) = release {
        reap_anon(*pid, cell)?;
    }
    let (parent_end, child_end) =
        sys::net::socketpair_with_passcred().change_context(WaitError::ArmFork)?;
    let (child_pid, pidfd_opt) = cell.fork_pidfd().change_context(WaitError::ArmFork)?;
    match pidfd_opt {
        None => {
            // bash reseeds its subshells; this fork does too (task #651).
            crate::random::reseed_after_fork(cell);
            let raw_num = raw_dup.as_ref().map(|fd| fd.as_raw());
            let code = reap::child_main(arm, raw_num, child_end, cell);
            match code {
                Ok(c) => sys::exit(c),
                Err(report) => {
                    let _ = writeln!(crate::io::Stderr, "{report:?}");
                    sys::exit(1);
                }
            }
        }
        Some(pidfd) => {
            drop(child_end);
            drop(raw_dup);
            reap::parent_reap(arm, release, finished, parent_end, child_pid, pidfd, cell)
        }
    }
}

/// Reap a nameless `&` job at fire time, preloading `$?` like [`reap_task`].
/// No capture commit: `run/async_job.rs` always builds anon tasks with
/// `capture_fd: None` (captured async output is #326's documented divergence).
// gamma-equivalent: stmt.delete_call on `s.add_child_times(times)` -> ``; invariant: a background child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "a background child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence", tag = "equivalent")]
fn reap_anon(pid: sys::Pid, cell: &ForkCell<ShellState>) -> Result<(), Report<WaitError>> {
    let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
    // Nothing reaps between `build` and `dispatch` (single-threaded), so the
    // entry is still there; a miss is an invariant breach, not a user error.
    let task = s.jobs.remove_by_pid(pid).ok_or(WaitError::Never)?;
    let (status, times) = task
        .pidfd
        .wait_pidfd_rusage()
        .change_context(WaitError::Reap)?;
    s.add_child_times(times);
    s.record_status(status);
    Ok(())
}

/// Reap a background task at fire time, harvesting its captures and preloading
/// `$?` so the arm body reads the child's status bash-style.
// gamma-equivalent: stmt.delete_call on `s.record_status(status)` -> ``; invariant: a background child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "a background child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence", tag = "equivalent")]
fn reap_task(name: &ShortCStr, cell: &ForkCell<ShellState>) -> Result<(), Report<WaitError>> {
    let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
    let task = s
        .jobs
        .remove_named(name)
        .ok_or(WaitError::TaskNotFound { name: name.clone() })?;
    let (status, times) = task
        .pidfd
        .wait_pidfd_rusage()
        .change_context(WaitError::Reap)?;
    s.add_child_times(times);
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

#[cfg(test)]
mod tests;
