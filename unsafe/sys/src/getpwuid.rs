// mutants: -C --test -C getpwuid -- -E 'binary(getpwuid)'

//! `getpwuid(3)` — the password-database lookup behind the prompt's `\u`; the
//! value lives in `sys` because the safe crates never call libc.

use core::ffi::CStr;

use crate::SyscallError;

/// `getpwuid(3)` — the login name for `uid` written into `buf`,
/// NUL-trimmed length returned. `Ok(None)` when there is no entry: glibc
/// returns NULL and leaves errno alone, so "no entry" is the answer, not
/// an error the user fixes (STYLE §4.12) — the prompt layer decides the
/// display. A buffer too small for the name answers `Err(E2BIG)`, never
/// `Ok(None)`: the two meanings must not conflate.
pub fn getpwuid(uid: u32, buf: &mut [u8]) -> Result<Option<usize>, SyscallError> {
    // SAFETY: `getpwuid` accepts any `uid_t` value; it returns NULL with no
    // entry, else a pointer to a static `passwd` object it owns.
    let pw = unsafe { libc::getpwuid(uid as libc::uid_t) };
    if pw.is_null() {
        return Ok(None);
    }
    // SAFETY: `pw` is non-null and a real entry's `pw_name` points to a
    // NUL-terminated C string owned by libc; copied out immediately.
    let bytes = unsafe { CStr::from_ptr((*pw).pw_name) }.to_bytes();
    if bytes.len() > buf.len() {
        return Err(SyscallError::E2BIG("getpwuid"));
    }
    if let Some(slot) = buf.get_mut(..bytes.len()) {
        slot.copy_from_slice(bytes);
    }
    Ok(Some(bytes.len()))
}
