// mutants: --test-lib

//! The shared `write_all` loop for [`ImportedFd`](crate::ImportedFd) and
//! [`LocalFd`](crate::LocalFd), written once so the two fd types cannot
//! drift apart (LESSONS: "A write_all that breaks on 0 reports success
//! with data dropped").
//!
//! The trap handler has no `SA_RESTART` (`signal.rs::set_action`), so a
//! handled signal answers `EINTR`; a partial count is already retained in
//! `remaining`, so retrying on `EINTR` is always correct for a write and
//! no per-site policy table is needed (unlike `fd_read`'s reads, where
//! sinks and caps make the decision site-specific).

use crate::SyscallError;

/// Write all of `buf` through `write`, retrying on short writes and on
/// `EINTR` (a handled signal consumes no bytes, so resuming from
/// `remaining` is sound). A 0-byte write on a non-empty remainder is
/// [`SyscallError::ZeroWrite`], not success: the data was dropped.
/// Any other error propagates unchanged.
pub(crate) fn write_all_with(
    write: &mut dyn FnMut(&[u8]) -> Result<usize, SyscallError>,
    buf: &[u8],
) -> Result<(), SyscallError> {
    let mut remaining = buf;
    while !remaining.is_empty() {
        match write(remaining) {
            Ok(0) => return Err(SyscallError::ZeroWrite),
            Ok(n) => remaining = remaining.get(n..).ok_or(SyscallError::Never)?,
            Err(e) if e.errno() == libc::EINTR => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
