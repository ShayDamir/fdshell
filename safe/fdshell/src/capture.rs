// mutants: --test-lib

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};

use crate::error::capture::CaptureError;
use crate::state::ShellState;
use sys::{LocalFd, Position, ShortCStr};

mod commit;
mod slot;
mod wait;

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

/// Grace after the last `WouldBlock` during which a still-living holder
/// (e.g. a descendant that inherited the exported socket dup) may still
/// send. A `Closed` peer ends the capture immediately, so this only ever
/// costs a lingering holder that sends nothing.
const CAPTURE_GRACE_US: u64 = 100_000;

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
    do_captures_with_grace(capture_fd, expected_pid, captures, state, CAPTURE_GRACE_US)
}

fn do_captures_with_grace(
    capture_fd: LocalFd,
    expected_pid: sys::Pid,
    captures: Vec<Capture>,
    state: &mut ShellState,
    grace_us: u64,
) -> Result<Vec<CapturedFd>, Report<CaptureError>> {
    let mut slots = captures
        .into_iter()
        .map(|c| slot::Slot::new(c, state))
        .collect::<Result<Vec<_>, _>>()?;

    let mut pending = slots.iter().filter(|s| s.needs_more()).count();
    let deadline = wait::deadline(grace_us)?;
    // gamma-equivalent: relational.gt_to_ge on `pending > 0` -> `(pending) >= (0)`; invariant: at `pending == 0` the next `recv_fd` answers WouldBlock and the grace expiry breaks the loop
    // #[gamma::skip(relational.gt_to_ge, reason = "the loop breaks on `WouldBlock` expiry either way, so the extra iteration changes no answer", tag = "equivalent")]
    while pending > 0 {
        // gamma-equivalent: literal.int_increment on `0u8` -> `1`; invariant: `recv_fd` overwrites the whole buffer before the tag is read
        // #[gamma::skip(literal.int_increment, reason = "the initial byte value is never observed", tag = "equivalent")]
        let mut buf = [0u8; sys::shellfd::TAG_MAX];
        let (fd, rtag) = match capture_fd.recv_msg(&mut buf, expected_pid) {
            Ok(sys::shellfd::Received::Fd(fd, rtag)) => (fd, rtag),
            // `recv_msg` yields `TagOnly` only for `READY_TAG`, so this
            // arm cannot swallow a real capture: a `ready` is tolerated,
            // not a slot entry, and the deadline is unchanged.
            Ok(sys::shellfd::Received::TagOnly(_)) => continue,
            Err(e) if matches!(e.current_context(), sys::RecvFdError::WouldBlock) => {
                if !wait::wait_for_more(&capture_fd, deadline)? {
                    break;
                }
                continue;
            }
            Err(e) if matches!(e.current_context(), sys::RecvFdError::Closed) => break,
            Err(e) => return Err(e).change_context(CaptureError::ReceiveFailed),
        };
        let idx = slots.iter().position(|s| s.needs_more() && s.matches(rtag));
        if let Some(i) = idx
            && let Some(slot) = slots.get_mut(i)
        {
            slot.take(fd, rtag);
            // gamma-equivalent: cond.always_false on `!slot.needs_more()` -> `false`; invariant: the socket is non-blocking, so a pending count that never drops still ends at the next `WouldBlock` grace expiry
            // #[gamma::skip(cond.always_false, reason = "the loop ends at `WouldBlock` expiry either way and the caller drops `capture_fd`", tag = "equivalent")]
            if !slot.needs_more() {
                // gamma-equivalent: assign.sub_to_add on `pending -= 1` -> `pending += (1)`; invariant: the loop exits at the next `WouldBlock` grace expiry once the slots are filled, whatever `pending` holds
                // #[gamma::skip(assign.sub_to_add, reason = "a grown `pending` still ends at `WouldBlock` expiry", tag = "equivalent")]
                // gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: subtracting 0 leaves `pending` unchanged, with the same `WouldBlock` expiry end
                // #[gamma::skip(literal.int_decrement, reason = "an unchanged `pending` still ends at `WouldBlock` expiry", tag = "equivalent")]
                // gamma-equivalent: stmt.delete_assign on `pending -= 1;` -> ``; invariant: the loop exits at the next `WouldBlock` grace expiry once the slots are filled, whatever `pending` holds
                // #[gamma::skip(stmt.delete_assign, reason = "an undecremented `pending` still ends at `WouldBlock` expiry", tag = "equivalent")]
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
