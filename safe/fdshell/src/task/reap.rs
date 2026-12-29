// mutants: --include-test fdshell --include-test wait
use crate::error::task::TaskError;
use crate::state::ShellState;
use crate::task::Task;
use error_stack::{Report, ResultExt};
use sys::siginfo::WaitStatus;

/// Block on `task`'s pidfd and commit its captures on a clean exit.
// gamma-equivalent: stmt.delete_call on `state.add_child_times(times)` -> ``; invariant: a background child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "a background child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence", tag = "equivalent")]
pub(super) fn reap(task: Task, state: &mut ShellState) -> Result<WaitStatus, Report<TaskError>> {
    let (status, times) = task
        .pidfd
        .wait_pidfd_rusage()
        .change_context(TaskError::Wait)?;
    state.add_child_times(times);
    if let WaitStatus::Exited(0) = status {
        if let Some(report_fd) = task.report_fd {
            crate::state::report::drain_resumed(&report_fd, task.child_pid, state)
                .change_context(TaskError::Capture)?;
        }
        if let Some(capture_fd) = task.capture_fd {
            crate::capture::capture_and_commit(capture_fd, task.child_pid, task.captures, state)
                .change_context(TaskError::Capture)?;
        }
    }
    Ok(status)
}

/// Reap every background job: the named table, then the plain-`&` deque in
/// FIFO order. POSIX: `wait` with no operands returns 0 (measured against
/// bash), so the reaped statuses feed only the accumulated child times.
// gamma-equivalent: loop.continue_to_break on `continue` -> `break`; invariant: remove_named only misses for a key named_keys just handed back, which cannot happen; re-derive when: the reason's invariant stops holding
// #[gamma::skip(loop.continue_to_break, reason = "remove_named only misses for a key named_keys just handed back, which cannot happen", tag = "equivalent")]
pub(super) fn wait_all(state: &mut ShellState) -> Result<WaitStatus, Report<TaskError>> {
    for key in state.jobs.named_keys() {
        let Some(task) = state.jobs.remove_named(&key) else {
            continue;
        };
        reap(task, state)?;
    }
    for task in state.jobs.drain_anon() {
        reap(task, state)?;
    }
    Ok(WaitStatus::Exited(0))
}
