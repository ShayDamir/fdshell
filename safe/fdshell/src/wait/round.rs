// mutants: --include-test fdshell --include-test wait --include-test trap
mod resolve;
mod types;

pub(crate) use types::{PollEntry, ReleaseKey, Round};

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::fork_cell::ForkCell;

use crate::error::wait::WaitError;
use crate::parse::wait_block::{WaitBlock, WaitPattern};
use crate::state::ShellState;

/// The readiness an arm waits for.
enum Kind {
    Readable,
    Writable,
    Finished,
}

/// The requested and "ready" event bits for a kind (and whether the target is a pidfd).
fn events(kind: Kind, is_task: bool) -> (i16, i16) {
    use sys::poll::*;
    match kind {
        Kind::Readable => (POLLIN, POLLIN + POLLERR + POLLHUP + POLLNVAL),
        Kind::Writable => (POLLOUT, POLLOUT + POLLERR + POLLHUP + POLLNVAL),
        Kind::Finished => {
            if is_task {
                (POLLIN, POLLIN)
            } else {
                (POLLRDHUP + POLLHUP, POLLRDHUP + POLLHUP)
            }
        }
    }
}

/// Resolve every arm into the round's poll set, `after` arms and deadline.
pub(crate) fn build(
    block: &WaitBlock,
    cell: &ForkCell<ShellState>,
) -> Result<Round, Report<WaitError>> {
    let state = cell.borrow().change_context(WaitError::Never)?;
    let mut entries = Vec::new();
    let mut after_arms = Vec::new();
    let mut timeout_ms: Option<usize> = None;
    for (ai, arm) in block.arms.iter().enumerate() {
        match &arm.pattern {
            WaitPattern::After(ms) => {
                after_arms.push(ai);
                timeout_ms = Some(match timeout_ms {
                    Some(cur) => cur.min(*ms),
                    None => *ms,
                });
            }
            WaitPattern::Readable(r) => {
                entries.extend(resolve::resolve(r, ai, Kind::Readable, &state)?)
            }
            WaitPattern::Writable(r) => {
                entries.extend(resolve::resolve(r, ai, Kind::Writable, &state)?)
            }
            WaitPattern::Finished(r) => {
                entries.extend(resolve::resolve(r, ai, Kind::Finished, &state)?)
            }
        }
    }
    // Pending arms join the poll set on their pidfds (task #49): a ready
    // pidfd finalizes the arm instead of dispatching a new one. Only the
    // shell that owns them reaps — a forked arm child inherits a copy of
    // the table, but those pidfds are not its children.
    if state.shell_pid == sys::env::getpid() {
        for pending in &state.pending_arms {
            entries.push(PollEntry::reap(pending.pidfd.as_raw()));
        }
    }
    if entries.is_empty() && after_arms.is_empty() {
        bail!(WaitError::EmptyPoll);
    }
    let timeout = timeout_ms
        .map(|ms| i32::try_from(ms).unwrap_or(i32::MAX))
        .unwrap_or(-1);
    Ok(Round {
        entries,
        after_arms,
        timeout,
    })
}

#[cfg(test)]
mod tests;
