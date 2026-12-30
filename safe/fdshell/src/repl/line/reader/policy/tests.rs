#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use sys::errno::{EBADF, EISDIR};
use sys::setpgid::ProcessGroup;

/// The errno as the syscall actually answers it: `errno` has no typed variant of its own, so a
/// handled signal arrives through the `Other` carrier (the printed chain says `errno 4`), and the
/// predicate reads the errno — not the variant — so it holds for both roads.
fn other(errno: i32) -> SyscallError {
    SyscallError::Other {
        errno,
        syscall: "read",
    }
}

/// A process group by raw id, for the pure probe predicate.
fn group(raw: i32) -> Option<ProcessGroup> {
    Some(ProcessGroup::from_raw(raw))
}

/// `EINTR` is the one errno that retries unconditionally (task #18): a handler has flagged the
/// read, the terminal comes back, and the read is asked again. Both roads to it answer — the
/// typed variant and the `Other` carrier.
#[test]
fn eintr_is_asked_again() {
    assert!(not_mine_yet(other(EINTR)));
}

/// Every other errno stays the caller's report (task #585's per-site rule): `EIO` no longer
/// retries on the errno alone — its retry is the foreground probe's decision, pinned below —
/// and `EBADF` on a closed input and `EISDIR` on a directory are both the user's to fix, and
/// both are reachable on the prompt's stdin (`exec 0</some/dir` and a closed fd are enough).
/// A blanket "any error, ask again" would spin on them.
#[test]
fn every_other_errno_stays_the_callers_own_report() {
    assert!(!not_mine_yet(SyscallError::EIO("read")));
    assert!(!not_mine_yet(other(EIO)));
    assert!(!not_mine_yet(SyscallError::EBADF("read")));
    assert!(!not_mine_yet(other(EBADF)));
    assert!(!not_mine_yet(other(EISDIR)));
    assert!(!not_mine_yet(SyscallError::Never));
}

/// The `EIO` retry is the foreground probe: an `EIO` read retries only while another group
/// holds the terminal (task #862). Ours holding it, or either probe failing — a closed pty
/// master, a non-terminal stdin, a closed fd — propagates instead of spinning.
#[test]
fn eio_retries_only_while_another_group_holds_the_terminal() {
    assert!(held_by_other(group(10), group(20)));
    assert!(!held_by_other(group(10), group(10)));
    assert!(!held_by_other(None, group(20)));
    assert!(!held_by_other(group(10), None));
    assert!(!held_by_other(None, None));
}

/// The `EIO` guard on the errno: `eio_not_mine_yet` answers only for `EIO` itself, and in a
/// `no_std` test binary stdin is never a terminal, so the probe fails and even a genuine `EIO`
/// does not retry here — the closed-master shape, pinned end to end without a pty.
#[test]
fn eio_not_mine_yet_needs_an_eio_and_a_live_probe() {
    assert!(!eio_not_mine_yet(SyscallError::EIO("read"), &sys::IN));
    assert!(!eio_not_mine_yet(other(EIO), &sys::IN));
    assert!(!eio_not_mine_yet(other(EINTR), &sys::IN));
    assert!(!eio_not_mine_yet(other(EBADF), &sys::IN));
}
