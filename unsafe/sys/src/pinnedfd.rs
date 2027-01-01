//! The identity of a file descriptor a captured answer came from.
//!
//! A [`PinnedFd`] is the fd *number as data*, minted once at capture time
//! from a live descriptor's `as_raw()`. Afterwards it is only compared —
//! never used for I/O, never re-resolved through a path or a
//! `/proc/self/fd/N` round-trip. It is deliberately not a live descriptor:
//! no syscall, no `verify()`, no `CLOEXEC` question. Raw fd numbers live
//! only in this crate (STYLE §5.1), so the number's home is here.

use core::fmt;

/// The pinned identity of the fd an answer was captured from.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PinnedFd(i32);

impl PinnedFd {
    /// The identity for `raw`, or `None` for a negative number — a fd
    /// number cannot be negative. No syscall, no validity check.
    pub fn new(raw: i32) -> Option<Self> {
        (raw >= 0).then_some(Self(raw))
    }

    /// The fd number this identity was minted from.
    pub fn as_raw(self) -> i32 {
        self.0
    }
}

impl fmt::Display for PinnedFd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests;
