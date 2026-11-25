// mutants: -C --lib -C --test -C getrandom -- -E 'test(/^getrandom::/) | binary(getrandom)'

//! `getrandom(2)`: fill a caller's buffer from the kernel's entropy pool.
//!
//! `flags` is passed to the kernel verbatim: `0` draws from the urandom source
//! and **may block** until the pool has been initialised; [`GRND_NONBLOCK`]
//! does not block in that case but answers `EAGAIN`; an unknown flag answers
//! `EINVAL`. Reads of at most 256 bytes from an initialised source are always
//! complete and never interrupted by a signal — the manual page's preferred
//! mode of usage, and where the 16-byte session-key path sits. Larger requests
//! can come back short or with `EINTR`, so [`fill`] hands back the count the
//! kernel wrote instead of dropping it (checking it is the caller's job).
//! `ENOSYS` means a kernel without this call. No file descriptor is created,
//! so STYLE §5 is untouched; a non-empty buffer is the documented usage — at
//! length 0 the kernel never touches the pointer (the pinned measurement in
//! `getrandom/tests.rs`).

use crate::SyscallError;

/// The workspace's only `libc::GRND_NONBLOCK` mention, so no safe crate has to
/// name libc to ask for the pool's answer instead of a block (re-export
/// precedent: `tcgetattr.rs`'s `TCSANOW`).
pub const GRND_NONBLOCK: u32 = libc::GRND_NONBLOCK;

/// Fill `buf` from the entropy pool. `flags` is `0`, [`GRND_NONBLOCK`], or a
/// combination the kernel knows. Returns the number of bytes the kernel wrote:
/// equal to `buf.len()` for a read of at most 256 bytes from an initialised
/// source, possibly smaller for a bigger one.
pub fn fill(buf: &mut [u8], flags: u32) -> Result<usize, SyscallError> {
    // SAFETY: `buf.as_mut_ptr()` is a writable buffer of `buf.len()` bytes, and
    // the kernel writes exactly the returned count into it; at length 0 the
    // pointer (possibly dangling for an empty slice) is never dereferenced.
    // `flags` is passed verbatim and validated by the kernel: every bad value
    // answers an errno, which `cvt` reports.
    let filled = unsafe { libc::getrandom(buf.as_mut_ptr().cast(), buf.len(), flags) };
    Ok(crate::cvt(filled)? as usize)
}

#[cfg(test)]
mod tests;
