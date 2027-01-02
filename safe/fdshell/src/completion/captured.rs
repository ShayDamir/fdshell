//! The `Provider` over an already-captured decorator/daemon answer.
//!
//! The capture itself is the decorator runtime's job; this adapter only
//! parses it once, in [`Captured::new`], and answers the parsed set
//! as captured. It holds no live descriptor, no path string, and no
//! `/proc/self/fd/N` round-trip: the answer is keyed by the [`PinnedFd`]
//! it was captured from, identity as data, never re-resolved. The
//! `(buffer, cursor, word)` signature is kept for uniformity with the
//! seam — the captured answer already contains exactly what the source
//! returned, so `candidates()` does no prefix/substring filtering, no
//! dedup, no sort, and no trimming. Dedup and the shared cap are
//! applied once, by the engine's merge, when this provider is composed
//! through the engine's `extra` slot.

use alloc::vec::Vec;

use sys::PinnedFd;

use super::Provider;
use super::external;

/// A captured answer, parsed once, keyed by the fd it came from.
pub(crate) struct Captured {
    key: PinnedFd,
    candidates: Vec<Vec<u8>>,
}

impl Captured {
    /// Parse `captured` once under `key`. Over-cap or empty input
    /// parses to `[]`, so the seam's `decide()` yields `Nothing`.
    pub(crate) fn new(key: PinnedFd, captured: &[u8]) -> Self {
        Self {
            key,
            candidates: external::parse(captured),
        }
    }

    /// The pinned fd this answer was captured from.
    pub(crate) fn key(&self) -> PinnedFd {
        self.key
    }
}

impl Provider for Captured {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, _word: &[u8]) -> Vec<Vec<u8>> {
        self.candidates.clone()
    }
}

#[cfg(test)]
mod tests;
