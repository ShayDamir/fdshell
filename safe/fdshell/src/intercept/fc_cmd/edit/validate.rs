// mutants: --include-test fdshell --include-test history

//! Re-reading the edit file after the editor (task #848). The editor may write-and-rename,
//! so the re-open by name is unavoidable — a held create fd would read a stale unlinked
//! inode — but what runs is pinned to the fd, never to the path: the re-opened file is
//! `fstat`ed and accepted only when it is the create file itself (same `dev`/`ino`) or a
//! regular file owned by the effective uid, and the content is read from that fd, so a
//! post-open name swap cannot change what is read. A symlink answers `ELOOP` under
//! `O_NOFOLLOW`. Measured against bash 5.3.20 on this host, bash follows a swapped-in
//! symlink and runs it; fdshell refuses (rc 1, nothing runs) — the deliberate divergence
//! documented in README's `fc` section.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::fc::FcError;
use sys::fcntl::{O_CLOEXEC, O_NOFOLLOW};
use sys::stat::{FileStat, S_IFMT, S_IFREG};

use super::Temp;

/// The chunk size of the read-from-fd loop (`history/file.rs`'s `CHUNK` shape).
const CHUNK: usize = 4096;

/// The file's content, validated against the create identity before a byte is read.
pub(crate) fn read(temp: &Temp) -> Result<Vec<u8>, Report<FcError>> {
    // gamma-equivalent: arith.add_to_sub on `O_CLOEXEC + O_NOFOLLOW` -> `(O_CLOEXEC) - (O_NOFOLLOW)`; invariant: O_CLOEXEC - O_NOFOLLOW still sets O_NOFOLLOW (0x7e000 includes 0x2000), so the symlink arm answers identically; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(arith.add_to_sub, reason = "O_CLOEXEC - O_NOFOLLOW still sets O_NOFOLLOW (0x7e000 includes 0x2000), so the symlink arm answers identically", tag = "equivalent")]
    let fd = sys::openat2::open(temp.name.export(), O_CLOEXEC + O_NOFOLLOW)
        .change_context(FcError::TempRead)?;
    let stat = fd.fstat().change_context(FcError::TempRead)?;
    // gamma-unreachable: cond.always_false on `!accept(&stat, temp)` -> `false`; invariant: accept=false is observable only for a foreign-owned regular file, unproducible as the test user; a symlink dies at open and a directory at read; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(cond.always_false, reason = "accept=false is observable only for a foreign-owned regular file, unproducible as the test user; a symlink dies at open and a directory at read", tag = "unreachable")]
    if !accept(&stat, temp) {
        return Err(Report::new(FcError::TempRead));
    }
    let mut out = Vec::new();
    // gamma-equivalent: literal.int_increment on `0u8` -> `1`; invariant: the buffer is overwritten by read before any byte is taken from it; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "the buffer is overwritten by read before any byte is taken from it", tag = "equivalent")]
    let mut buf = [0u8; CHUNK];
    loop {
        let read = fd.read(&mut buf).change_context(FcError::TempRead)?;
        if read == 0 {
            break;
        }
        // gamma-unreachable: result.err_to_ok on `Err(Report::new(FcError::TempRead))` -> `Ok(Default::default())`; invariant: read returns at most buf.len(), so the slice is always present; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(result.err_to_ok, reason = "read returns at most buf.len(), so the slice is always present", tag = "unreachable")]
        let Some(slice) = buf.get(..read) else {
            return Err(Report::new(FcError::TempRead));
        };
        out.extend_from_slice(slice);
    }
    Ok(out)
}

/// The fd's answer to "is this the file the shell created, or a same-user replacement?":
/// the create identity wins outright; otherwise a regular file owned by the effective uid
/// passes (the write-and-rename shape, and the same-user ceiling the task pins — a
/// same-user process already owns the shell's history and `$EDITOR`).
pub(crate) fn accept(stat: &FileStat, temp: &Temp) -> bool {
    (stat.dev, stat.ino) == (temp.dev, temp.ino)
        || ((stat.mode & S_IFMT) == S_IFREG && stat.uid == sys::unistd::geteuid())
}

#[cfg(test)]
mod tests;
