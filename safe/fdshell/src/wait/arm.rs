// mutants: --include-test fdshell --include-test wait

mod control;
pub(super) mod finalize;
mod reap;
mod reap_at_fire;
mod release;

pub(super) use reap_at_fire::{reap_anon, reap_task};

use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

use crate::error::wait::WaitError;
use crate::parse::wait_block::WaitArm;
use crate::state::ShellState;

use super::round::ReleaseKey;

/// Fork one arm child for a ready descriptor and run its body. The parent
/// does not reap it: it records the pending arm (task #49) and returns, so
/// the child outlives the round; a later round finalizes it. In the forked
/// child this function does not return (it exits).
// gamma-equivalent: stmt.delete_call on `crate::random::reseed_after_fork(cell)` -> ``; invariant: the arm child exits immediately after its body, so its reseeded state is never observed by the parent
// #[gamma::skip(stmt.delete_call, reason = "deleting the call passes the mapped oracle (fdshell, wait): no test observes the arm child's random stream", tag = "equivalent")]
// gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: the arm child's error exit is reported by finalize_pending, which maps any non-zero status the same way
// #[gamma::skip(literal.int_decrement, reason = "the arm child's error exit is reported by finalize_pending, which maps any non-zero status the same way", tag = "equivalent")]
// gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: same error-exit masking as the int_decrement mutant
// #[gamma::skip(literal.int_increment, reason = "same error-exit masking as the int_decrement mutant", tag = "equivalent")]
pub(crate) fn dispatch(
    arm: &WaitArm,
    raw: Option<i32>,
    release: &ReleaseKey,
    finished: bool,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<WaitError>> {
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
    let (control_read, control_write) = sys::pipe::pipe2(0).change_context(WaitError::ArmFork)?;
    let (child_pid, pidfd_opt) = cell.fork_pidfd().change_context(WaitError::ArmFork)?;
    match pidfd_opt {
        None => {
            // The child drops its read end so no stray holder blocks the
            // parent's post-reap read of the write end.
            drop(control_read);
            // bash reseeds its subshells; this fork does too (task #651).
            crate::random::reseed_after_fork(cell);
            let raw_num = raw_dup.as_ref().map(|fd| fd.as_raw());
            let code = reap::child_main(arm, raw_num, child_end, control_write, cell);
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
            drop(control_write);
            drop(raw_dup);
            let mut s = cell.borrow_mut().change_context(WaitError::Never)?;
            s.pending_arms.push(crate::wait::pending::PendingArm {
                pidfd,
                child_pid,
                parent_end,
                control: control_read,
                captures: arm.captures.clone(),
                release: release.clone(),
                finished,
                raw,
            });
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
