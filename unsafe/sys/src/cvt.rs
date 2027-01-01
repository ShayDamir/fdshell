// mutants: --include-test rw
use crate::SyscallError;

/// Convert a libc return value: `-1` means failure and carries the last
/// errno; anything else is the success value.
pub fn cvt(ret: isize) -> Result<isize, SyscallError> {
    (ret != -1).then_some(ret).ok_or_else(errno_err)
}

/// Like [`cvt`], but for libc calls that return a 64-bit value (e.g. `off_t`).
pub fn cvt64(ret: i64) -> Result<i64, SyscallError> {
    (ret != -1).then_some(ret).ok_or_else(errno_err)
}

/// The errno of the last failed libc call.
fn errno_err() -> SyscallError {
    // SAFETY: `__errno_location()` returns a valid pointer to thread-local errno,
    // guaranteed by the C runtime. Only called immediately after a failed libc call.
    unsafe { (*libc::__errno_location()).into() }
}
