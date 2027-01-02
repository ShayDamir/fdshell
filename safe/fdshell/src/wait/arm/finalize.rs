// mutants: --include-test fdshell --include-test wait

use error_stack::{Report, ResultExt, bail};
use sys::fork_cell::ForkCell;
use sys::{getrusage::CpuTimes, siginfo::WaitStatus};

use crate::error::wait::WaitError;
use crate::loop_control::LoopControl;
use crate::state::ShellState;
use crate::wait::pending::PendingArm;

/// Finalize the pending arm whose pidfd is `raw`, non-blockingly: reap the
/// arm child if it has exited, commit its captures, and apply the
/// keep/release protocol (`keep = exit 0 && !finished`). Returns the arm's
/// exit status and any `break`/`continue` it raised, both `None` while it
/// still runs (or when a forked child already consumed it) — the record is
/// then dropped, or retained for the next round's poll set, respectively.
pub(crate) fn finalize_pending(
    raw: i32,
    cell: &ForkCell<ShellState>,
) -> Result<(Option<i32>, Option<LoopControl>), Report<WaitError>> {
    let pending = {
        let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
        // The pending table is inherited by forked arm children, but their
        // pidfds are not the child's children: only the owning shell
        // finalizes (the `reap_procsub_bodies` gate).
        if s.shell_pid != sys::env::getpid() {
            return Ok((None, None));
        }
        let Some(pos) = s.pending_arms.iter().position(|p| p.pidfd.as_raw() == raw) else {
            bail!(WaitError::Never)
        };
        s.pending_arms.remove(pos)
    };
    match pending.pidfd.poll_exit() {
        Ok(Some((status, times))) => finalize_reaped(pending, status, times, cell),
        // Not exited yet: the pidfd stays in the next round's poll set.
        Ok(None) => {
            retain(pending, cell)?;
            Ok((None, None))
        }
        // A forked child already consumed the reap (cf. `reap_bodies`).
        Err(e) if e.errno() == sys::errno::ECHILD => Ok((None, None)),
        // A still-live arm is never dropped on a transient error.
        Err(_) => {
            retain(pending, cell)?;
            bail!(WaitError::Reap)
        }
    }
}

/// The reaped half: accrue CPU time, commit captures, keep or release, then
/// read the child's control frame (its write end is closed on exit).
fn finalize_reaped(
    pending: PendingArm,
    status: WaitStatus,
    times: CpuTimes,
    cell: &ForkCell<ShellState>,
) -> Result<(Option<i32>, Option<LoopControl>), Report<WaitError>> {
    {
        let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
        s.add_child_times(times);
    }
    if !pending.captures.is_empty() {
        let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
        crate::capture::capture_and_commit(
            pending.parent_end,
            pending.child_pid,
            pending.captures,
            &mut s,
        )
        .change_context(WaitError::ArmCapture)?;
    }
    let keep = status.exit_code() == 0 && !pending.finished;
    if !keep {
        let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
        s.apply_release(&pending.release)
            .change_context(WaitError::FdScopeSave)?;
    }
    let control = super::control::read(&pending.control);
    Ok((Some(status.exit_code()), control))
}

fn retain(pending: PendingArm, cell: &ForkCell<ShellState>) -> Result<(), Report<WaitError>> {
    let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
    s.pending_arms.push(pending);
    Ok(())
}

#[cfg(test)]
mod tests;
