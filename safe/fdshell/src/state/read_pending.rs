// mutants: --include-test fdshell --include-test read

//! The `read` line path's **putback buffer**: the bytes one `read(2)` chunk
//! carried past the end of the line, kept for the next `read` on the same source
//! (task #609). A pipe has no pushback, so once the kernel hands the bytes over
//! the shell owns them — bash's line reader keeps exactly these bytes, and
//! without them a second `read`, a `-n` cap, a `-d` split or a `while read` loop
//! loses everything the first line did not consume.
//!
//! The state layer owns only the **bookkeeping**: which source the bytes belong
//! to, and whether the descriptor behind that source is still the one they came
//! from. The reading itself stays in `intercept::read` (this module cannot name
//! `SourceFd` — `intercept::read` is private to `intercept`).
//!
//! The lifecycle gains one move with task #783: a redirect **scope** parks the
//! entry of each fd it redirects for the command's duration and returns it at
//! restore — the identity rule's **temporary** case, because after the restore
//! the fd is the descriptor the bytes belong to again. The drop-on-mismatch
//! rule answers the **permanent** reassignment (`exec <`) and is unchanged.

use alloc::vec::Vec;

use crate::error::cmd::CmdError;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use super::ShellState;

/// The source a buffer belongs to, two namespaces. The **fd number as the script
/// spelled it**: stdin is `"0"`, so `read x` and `read -u 0 x` share one buffer
/// the way they share bash's single fd-0 stream. The **fd var name**: `run_read`
/// clones the var's fd per call and the clone can land on a different number each
/// time, so the number cannot key it (the spelling alias `-u %foo` vs `-u 3`
/// therefore keeps two buffers — fdshell clones per call, bash does not).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ReadKey {
    Fd(ShortCStr),
    Var(ShortCStr),
}

/// The descriptor identity the bytes were taken from — `fstat`'s `dev` + `ino`,
/// the cheapest handle that survives a name. A stable name gets reassigned under
/// the buffer (`exec <`, `exec 3<`, a heredoc `dup2`, a scope restore, `unset %f`
/// followed by number reuse), and bytes from a different descriptor are no longer
/// this source's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Identity {
    pub(crate) dev: u64,
    pub(crate) ino: u64,
}

/// Buffered bytes plus the identity they were taken from.
pub(crate) struct Entry {
    pub(crate) identity: Identity,
    pub(crate) bytes: Vec<u8>,
}

impl ShellState {
    /// The bytes already read from `key`'s source and not yet consumed; empty
    /// when nothing is buffered. The entry is **taken** — one read per buffer —
    /// and `live` (the descriptor's current identity) is asked only when an entry
    /// exists, so the unbuffered path pays no syscall. A mismatch drops the entry
    /// and the read behaves exactly as it did before buffers existed; so does a
    /// `None` from `live` (the descriptor was closed under us).
    pub(crate) fn take_read_pending(
        &mut self,
        key: &ReadKey,
        live: impl FnOnce() -> Option<Identity>,
    ) -> Vec<u8> {
        let Some(entry) = self.read_pending.remove(key) else {
            return Vec::new();
        };
        if Some(entry.identity) != live() {
            return Vec::new();
        }
        entry.bytes
    }

    /// Record what the line did not consume so the next `read` on this source
    /// answers it. An empty tail stores nothing — the map holds only live buffers
    /// — and `live` is asked only when there is something to record. One chunk's
    /// tail per source bounds the memory, so nothing here needs a cap.
    pub(crate) fn store_read_pending(
        &mut self,
        key: ReadKey,
        live: impl FnOnce() -> Option<Identity>,
        bytes: Vec<u8>,
    ) {
        if bytes.is_empty() {
            return;
        }
        let Some(identity) = live() else {
            return;
        };
        self.read_pending.insert(key, Entry { identity, bytes });
    }

    /// Take the entry under fd `n`'s key out of the state and hand it to the
    /// caller — the redirect scope's park (task #783): the buffer waits for the
    /// descriptor the scope restores, so a `read` inside the scope reads the
    /// redirected source instead of swallowing the parser's tail. `None` when
    /// the fd holds no entry: the common case, one map probe and no syscall.
    ///
    /// A **negative** fd parks nothing and computes no key: no entry can live
    /// under one (`ImportedFd::from_number` rejects negatives, and a read from a
    /// negative fd fails before any store), so the guard keeps the render off a
    /// signed operand and the export fails `EBADF` exactly as before.
    pub(crate) fn park_read_pending(
        &mut self,
        fd: i32,
    ) -> Result<Option<(ReadKey, Entry)>, Report<CmdError>> {
        if fd < 0 {
            return Ok(None);
        }
        let key = fd_key(fd)?;
        Ok(self.read_pending.remove(&key).map(|entry| (key, entry)))
    }

    /// Put a parked entry back under its key, **replacing** whatever the
    /// command stored there meanwhile: the tail a `read` left on a redirected
    /// source dies with the scope, that descriptor closing with it.
    pub(crate) fn unpark_read_pending(&mut self, key: ReadKey, entry: Entry) {
        self.read_pending.insert(key, entry);
    }
}

/// The `ReadKey::Fd` of a **non-negative** fd number: its decimal spelling, the
/// namespace `intercept/read/putback.rs` writes stdin under (`"0"`). The
/// hand-rolled render keeps the allocation to the digits themselves, and it
/// renders digits only: `parse/redirect.rs::parse_fd` parses a *signed*
/// io-number prefix, so a target can be negative (`-1<` arrives as `-1`), and
/// the render would overflow there. `park_read_pending` guards the sign before
/// calling; the render itself stays sign-blind.
fn fd_key(fd: i32) -> Result<ReadKey, Report<CmdError>> {
    // Most-significant-first divisor walk: find the largest power of ten
    // not exceeding `fd`, then peel one digit per step. Digits carry no
    // NUL, so `push_byte` cannot fail; the impossible failure maps to
    // `Never` (§4.10), never `unwrap`/`expect` (§4.9).
    let mut divisor = 1;
    while fd / divisor >= 10 {
        divisor *= 10;
    }
    let mut key = ShortCStr::new();
    let mut rest = fd;
    while divisor >= 1 {
        key.push_byte(b'0' + (rest / divisor) as u8)
            .change_context(CmdError::Never)?;
        rest %= divisor;
        divisor /= 10;
    }
    Ok(ReadKey::Fd(key))
}

#[cfg(test)]
mod tests;
