// mutants: --include-test fdshell --include-test wait
//! The arms a `wait` round has dispatched but not yet reaped (task #49).
//!
//! Dispatching an arm child no longer blocks the round in the parent: the
//! parent records the child's pidfd, capture socket and keep/release
//! context here and returns. The next round polls the pidfd (see
//! `round::build`), so the child outlives the round that fired it, and an
//! fd with a live arm child stays out of the poll set meanwhile — the
//! child owns consumption of `%?`, and the kernel buffers unread data.
//! The record is also the reentrancy guard: a raw with a live arm is never
//! re-dispatched.

use alloc::vec::Vec;
use sys::{LocalFd, Pid};

use crate::capture::Capture;
use crate::wait::round::ReleaseKey;

/// One dispatched arm child awaiting finalization in a later round.
pub(crate) struct PendingArm {
    /// The arm child's pidfd, polled for exit by the next round.
    pub pidfd: LocalFd,
    /// The arm child's pid, the capture commit's expected sender.
    pub child_pid: Pid,
    /// The parent's capture-socket end, drained at finalization.
    pub parent_end: LocalFd,
    /// The parent's end of the control pipe: the arm child writes its
    /// `break`/`continue` frame here (task #50), read at finalization.
    pub control: LocalFd,
    /// The arm's captures, committed at finalization.
    pub captures: Vec<Capture>,
    /// What to release when the arm does not keep its fd.
    pub release: ReleaseKey,
    /// A `finished` arm never keeps, whatever its exit status.
    pub finished: bool,
    /// The matched descriptor's raw number — the guard key. `None` for an
    /// `after` arm, which matches no descriptor.
    pub raw: Option<i32>,
}
