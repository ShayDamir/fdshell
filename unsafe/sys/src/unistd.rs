// mutants: -C --test -C unistd -- -E 'binary(unistd)'

//! `<unistd.h>` wrappers — the process-identity queries the prompt escapes
//! need: `geteuid` for `\$`, `gethostname` for `\h`/`\H`, `ttyname` for `\l`.
//! The `test` owner primaries `-O`/`-G` compare against the effective ids, so
//! `geteuid` and `getegid` are theirs too.
//! Strings are written into a caller-provided buffer and the length
//! returned: the prompt is hot and holds a stack buffer, so no `Vec` is
//! allocated for a value used once per render.

use core::ffi::CStr;

use crate::{ImportedFd, LocalFd, SyscallError};

/// `geteuid(2)` — the effective uid. Infallible on Linux (glibc caches it),
/// like `env::getpid()`.
pub fn geteuid() -> u32 {
    // SAFETY: `geteuid()` always succeeds; it takes no arguments and touches
    // no memory.
    unsafe { libc::geteuid() }
}

/// `getegid(2)` — the effective gid. Infallible on Linux (glibc caches it),
/// like `geteuid()`.
pub fn getegid() -> u32 {
    // SAFETY: `getegid()` always succeeds; it takes no arguments and touches
    // no memory.
    unsafe { libc::getegid() }
}

/// `gethostname(2)` — the UTS node name written into `buf`, NUL-trimmed
/// length returned. A buffer too small to hold the name and its NUL
/// answers `E2BIG`: the kernel limit sits below every caller's buffer,
/// so this is the too-small guard, not a truncation branch.
pub fn gethostname(buf: &mut [u8]) -> Result<usize, SyscallError> {
    // SAFETY: `buf` is writable memory of `buf.len()` bytes.
    crate::cvt(unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } as isize)?;
    // The successful call NUL-terminates within `buf` unless the name
    // outgrew it; a missing NUL is the too-small answer.
    let Some(len) = buf.iter().position(|&b| b == 0) else {
        return Err(SyscallError::E2BIG("gethostname"));
    };
    Ok(len)
}

impl LocalFd {
    /// `ttyname(3)` — the terminal path this fd names, written into `buf`,
    /// NUL-trimmed length returned; `Err` (errno) when the fd is not a
    /// terminal, `E2BIG` when `buf` cannot hold the path.
    pub fn ttyname(&self, buf: &mut [u8]) -> Result<usize, SyscallError> {
        ttyname_raw(self.as_raw(), buf)
    }
}

impl ImportedFd {
    /// `ttyname(3)` — the terminal path this fd names, written into `buf`,
    /// NUL-trimmed length returned; `Err` (errno) when the fd is not a
    /// terminal, `E2BIG` when `buf` cannot hold the path.
    pub fn ttyname(&self, buf: &mut [u8]) -> Result<usize, SyscallError> {
        ttyname_raw(self.as_raw(), buf)
    }
}

/// The one `<unistd.h>` call behind both fd-type impls (raw fds are legal
/// inside this crate, STYLE §5.1). The glibc-static buffer is copied out
/// immediately — the next call may reuse it.
fn ttyname_raw(fd: i32, buf: &mut [u8]) -> Result<usize, SyscallError> {
    // SAFETY: `fd` is a valid open fd by the caller's type invariant;
    // `ttyname` returns NULL and sets errno for a non-terminal fd, else a
    // pointer into a glibc-static buffer.
    let ptr = unsafe { libc::ttyname(fd) };
    if ptr.is_null() {
        // SAFETY: `__errno_location` returns a valid pointer to thread-local
        // errno, read immediately after the failed call.
        return Err(unsafe { *libc::__errno_location() }.into());
    }
    // SAFETY: `ptr` is non-null, so it points to a NUL-terminated C string
    // owned by glibc; copied before any further libc call.
    let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes();
    if bytes.len() > buf.len() {
        return Err(SyscallError::E2BIG("ttyname"));
    }
    if let Some(slot) = buf.get_mut(..bytes.len()) {
        slot.copy_from_slice(bytes);
    }
    Ok(bytes.len())
}
