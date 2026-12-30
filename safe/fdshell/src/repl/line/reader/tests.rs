#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::LineReader;
use sys::SyscallError;
use sys::errno::{EBADF, EINTR, EIO};

/// The errno as the syscall actually answers it: the `Other` carrier.
fn other(errno: i32) -> SyscallError {
    SyscallError::Other {
        errno,
        syscall: "read",
    }
}

/// A read that answers `EINTR` once, then bytes: the retry loop asks again and
/// the second answer is the chunk (task #18's turn-taking half, pinned without
/// a signal handler — LESSONS: "A real signal handler relies on glibc's
/// `sigaction` to fill the restorer").
#[test]
fn an_eintr_is_asked_again() {
    let mut reader = LineReader::new();
    let mut calls = 0;
    let read = |_buf: &mut [u8]| -> Result<usize, SyscallError> {
        calls += 1;
        if calls == 1 { Err(other(EINTR)) } else { Ok(3) }
    };
    assert_eq!(reader.fill_with(read).unwrap(), 3);
    assert_eq!(calls, 2);
}

/// `EIO` on a non-terminal stdin propagates: the probe fails, so the read is
/// not retried (task #862's closed-master shape). `EBADF` propagates the same
/// way, on the caller's report (task #585's per-site rule).
#[test]
fn a_non_retryable_errno_propagates() {
    let mut reader = LineReader::new();
    assert!(reader.fill_with(|_buf| Err(other(EIO))).is_err());
    assert!(
        reader
            .fill_with(|_buf| Err(SyscallError::EBADF("read")))
            .is_err()
    );
    assert!(reader.fill_with(|_buf| Err(other(EBADF))).is_err());
}
