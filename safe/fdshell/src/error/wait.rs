//! `wait` event-case round errors.

use sys::ShortCStr;

/// [WaitError] `wait` round errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum WaitError {
    /// poll failed
    Poll,
    /// `wait` has nothing to poll (no ready-capable arm)
    EmptyPoll,
    /// {name} is not set
    NoFd { name: ShortCStr },
    /// {name} is not an fd array
    NotAnArray { name: ShortCStr },
    /// {name} is not a background task
    TaskNotFound { name: ShortCStr },
    /// `wait` arm fork failed
    ArmFork,
    /// draining a `wait` arm's captures failed
    ArmCapture,
    /// reaping a background task failed
    Reap,
    /// failed to save an fd binding for the block scope (task #46)
    FdScopeSave,
    /// impossible error state (should never occur)
    // Truly never: ten sites, two classes. Nine are ForkCell borrows (`wait/arm/reap.rs`
    // six, `wait/arm.rs` two, `wait/round.rs` one), and a clash needs a borrow held
    // across a nested borrow of the same cell — the tree keeps that rule, and the fork
    // child cannot inherit a stale count (`reset_after_fork`). The tenth is an invariant
    // `ok_or`: `wait/arm.rs`'s `remove_by_pid` miss, which the code documents as
    // unreachable (nothing reaps between `build` and `dispatch` — single-threaded); the
    // named-job miss beside it is the domain answer, measured — a `wait` block's
    // `%&nosuch` prints "nosuch is not a background task" (`TaskNotFound`).
    // Chore #516, re-verified #579: excluded from later respawns.
    // LESSONS: "Never hold a ForkCell borrow across a recursive call"
    Never,
}

impl core::error::Error for WaitError {}
