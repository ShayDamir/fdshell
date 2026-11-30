#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use sys::errno::{EBADF, EISDIR};

/// The errno as the syscall actually answers it: `errno` has no typed variant of its own, so a
/// handled signal arrives through the `Other` carrier (the printed chain says `errno 4`), and the
/// predicate reads the errno — not the variant — so it holds for both roads.
fn other(errno: i32) -> SyscallError {
    SyscallError::Other {
        errno,
        syscall: "read",
    }
}

/// The two errnos a policed terminal answers mean "ask again" (task #18): `EIO` is the kernel's
/// answer to a background group's read when the polling signal is blocked or ignored, `EINTR` is
/// its answer when a handler has flagged it. Both are the reader's own business.
#[test]
fn the_two_turn_taking_errnos_are_asked_again() {
    assert!(not_mine_yet(SyscallError::EIO("read")));
    assert!(not_mine_yet(other(EIO)));
    assert!(not_mine_yet(other(EINTR)));
}

/// Every other errno stays the caller's report (task #585's per-site rule): `EBADF` on a closed
/// input and `EISDIR` on a directory are both the user's to fix, and both are reachable on the
/// prompt's stdin — `exec 0</some/dir` and a closed fd are enough. A blanket "any error, ask again"
/// would spin on them, so they are named here; the rows that run the policy end to end are the pty
/// rows of `tests/job_control.rs`, since a `no_std` test binary never runs a `sigaction`ed handler
/// (LESSONS: "A real signal handler relies on glibc's `sigaction` to fill the restorer").
#[test]
fn every_other_errno_stays_the_callers_own_report() {
    assert!(!not_mine_yet(SyscallError::EBADF("read")));
    assert!(!not_mine_yet(other(EBADF)));
    assert!(!not_mine_yet(other(EISDIR)));
    assert!(!not_mine_yet(SyscallError::Never));
}
