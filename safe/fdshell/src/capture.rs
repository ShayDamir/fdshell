// mutants: --test-lib

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};

use crate::error::capture::CaptureError;
use crate::state::ShellState;
use sys::{LocalFd, Position, ShortCStr};

mod commit;
mod slot;

pub use commit::{CapturedFd, capture_and_commit};

#[cfg(test)]
mod tests;

// Clone required by pipeline.rs (cmd.captures.clone()).
// Debug + PartialEq are test-only — quarantined behind cfg_attr.
#[derive(Clone)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Capture {
    pub var: ShortCStr,
    pub tag: Option<ShortCStr>,
    pub force: bool,
    /// Bounded capture: append at most this many entries to the array var.
    pub cap: Option<usize>,
    /// Position of the capture token in the source line.
    pub set_at: Position,
}

/// Receive fds from `capture_fd`, match them against captures, stage results.
///
/// Unbounded captures take exactly one fd; bounded ones (`cap: Some(n)`)
/// append to an array var up to `n` entries in total, closing excess fds.
/// Commit the result with `commit_captured`.
///
/// `$_` and the `:=` reports travel on a dedicated socketpair (task #842),
/// so every message on this stream is a capture's own.
pub fn do_captures(
    capture_fd: LocalFd,
    expected_pid: sys::Pid,
    captures: Vec<Capture>,
    state: &mut ShellState,
) -> Result<Vec<CapturedFd>, Report<CaptureError>> {
    let mut slots = captures
        .into_iter()
        .map(|c| slot::Slot::new(c, state))
        .collect::<Result<Vec<_>, _>>()?;

    let mut pending = slots.iter().filter(|s| s.needs_more()).count();
    // gamma-equivalent: relational.gt_to_ge on `pending > 0` -> `(pending) >= (0)`; invariant: the socket is non-blocking, so at pending == 0 the next recv_fd answers EAGAIN, which recv_fd maps to Closed and the loop breaks on either way; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(relational.gt_to_ge, reason = "the socket is non-blocking, so at pending == 0 the next recv_fd answers EAGAIN, which recv_fd maps to Closed and the loop breaks on either way", tag = "equivalent")]
    while pending > 0 {
        // gamma-equivalent: literal.int_increment on `0u8` -> `1`; invariant: recv_fd overwrites the whole buffer before the tag is read; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.int_increment, reason = "recv_fd overwrites the whole buffer before the tag is read", tag = "equivalent")]
        let mut buf = [0u8; sys::shellfd::TAG_MAX];
        let (fd, rtag) = match capture_fd.recv_fd(&mut buf, expected_pid) {
            Ok(v) => v,
            Err(e) => {
                let ctx = e.current_context();
                if matches!(*ctx, sys::RecvFdError::Closed) {
                    break;
                }
                return Err(e).change_context(CaptureError::ReceiveFailed);
            }
        };
        let idx = slots.iter().position(|s| s.needs_more() && s.matches(rtag));
        if let Some(i) = idx
            && let Some(slot) = slots.get_mut(i)
        {
            slot.take(fd, rtag);
            // gamma-equivalent: cond.always_false on `!slot.needs_more()` -> `false`; invariant: the socket is non-blocking, so a pending count that never drops still ends at the next EAGAIN, mapped to Closed; the caller drops capture_fd either way; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(cond.always_false, reason = "the socket is non-blocking, so a pending count that never drops still ends at the next EAGAIN, mapped to Closed; the caller drops capture_fd either way", tag = "equivalent")]
            if !slot.needs_more() {
                // gamma-equivalent: assign.sub_to_add on `pending -= 1` -> `pending += (1)`; invariant: same non-blocking end as the always_false mutant: the loop still exits at EAGAIN and the slots are all filled; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(assign.sub_to_add, reason = "same non-blocking end as the always_false mutant: the loop still exits at EAGAIN and the slots are all filled", tag = "equivalent")]
                // gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: subtracting 0 leaves pending unchanged, with the same non-blocking end as the delete mutant; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(literal.int_decrement, reason = "subtracting 0 leaves pending unchanged, with the same non-blocking end as the delete mutant", tag = "equivalent")]
                // gamma-equivalent: stmt.delete_assign on `pending -= 1;` -> ``; invariant: same non-blocking end: the loop still exits at EAGAIN once the slots are filled; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(stmt.delete_assign, reason = "same non-blocking end: the loop still exits at EAGAIN once the slots are filled", tag = "equivalent")]
                pending -= 1;
            }
        }
    }

    let unmet = slots.iter().filter(|s| !s.satisfied()).count();
    if unmet > 0 {
        let received = slots.iter().map(|s| s.entries.len()).sum::<usize>();
        bail!(CaptureError::Incomplete {
            expected: unmet + received,
            received,
        });
    }
    let mut out = Vec::with_capacity(slots.len());
    for slot in slots {
        out.push(slot.finish()?);
    }
    Ok(out)
}
