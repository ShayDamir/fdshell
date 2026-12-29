// mutants: --include-test fdshell --include-test fg --include-test job_control

//! XCU's removal, `fg`'s half (task #681): when the job `fg` waited for terminates, the
//! shell removes it from the list of jobs known in the shell. The removal is **the reap of
//! an already-reaped child** — `fg`'s own stop-aware wait consumed the child — so the
//! removal must not go through `task::reap_reported` (its `wait_pidfd_rusage` answers
//! `ECHILD` and the run aborts at rc 1, measured against bash); it performs the reap's
//! other two halves itself — the child-time accrual through `add_child_times`, and the
//! report drain and capture-commit of a clean exit — the mechanism of LESSONS:
//! "Report-then-forget removal must reap".
//! On a **stop** the caller does not call this at all: the row stays, because bash keeps
//! stopped jobs listed (measured).
//!
//! Pins: the in-process rows here (both tables; the commit through the capture mechanism,
//! and a non-zero status that commits nothing), and the bash-parity rows of
//! `safe/fdshell/tests/fg.rs`, where the answer after `fg` is silence and `$?` only.

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::state::jobs::list::JobRow;
use error_stack::{Report, ResultExt};
use sys::getrusage::CpuTimes;
use sys::siginfo::WaitStatus;

/// The removal, after the wait that already reaped the child: take the row out of the
/// table it came from — the name/pid shape the listing's removals use — and do the two
/// halves the reap would have done. Nothing here waits: the child is gone.
// gamma-equivalent: stmt.delete_call on `state.add_child_times(times)` -> ``; invariant: a fg'd child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence; the same call is pinned in postlaunch; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "a fg'd child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence; the same call is pinned in postlaunch", tag = "equivalent")]
pub(crate) fn forget(
    row: &JobRow,
    state: &mut ShellState,
    status: &WaitStatus,
    times: CpuTimes,
) -> Result<(), Report<CmdError>> {
    let task = match &row.name {
        Some(name) => state.jobs.remove_named(name),
        None => state.jobs.remove_by_pid(row.pid),
    }
    .ok_or(Report::new(CmdError::Never))?;
    state.add_child_times(times);
    if matches!(status, WaitStatus::Exited(0)) {
        if let Some(report_fd) = task.report_fd {
            crate::state::report::drain_resumed(&report_fd, task.child_pid, state)
                .change_context(CmdError::Task)?;
        }
        if let Some(capture_fd) = task.capture_fd {
            crate::capture::capture_and_commit(capture_fd, task.child_pid, task.captures, state)
                .change_context(CmdError::Task)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
