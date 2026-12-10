// mutants: -C --test -C openat2 -- -E 'binary(openat2)'

use crate::fcntl::{O_CLOEXEC, O_CREAT};
use crate::{AtFd, LocalFd};
use core::ffi::CStr;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenHow {
    pub flags: u64,
    pub mode: u64,
    pub resolve: u64,
}

impl OpenHow {
    pub fn new(flags: u64, mode: u64) -> Self {
        OpenHow {
            flags,
            mode,
            resolve: 0,
        }
    }
}

/// The `RESOLVE_*` bit values, verbatim from the uapi header
/// (`include/uapi/linux/openat2.h`): they are **not** in name order —
/// `NO_XDEV` is bit 0 and `NO_SYMLINKS` is bit 2. A copy from memory swapped
/// the two (task #229); the errno pins in `tests/openat2.rs` keep them honest.
pub const RESOLVE_NO_XDEV: u64 = 1;
pub const RESOLVE_NO_MAGICLINKS: u64 = 2;
pub const RESOLVE_NO_SYMLINKS: u64 = 4;
pub const RESOLVE_BENEATH: u64 = 8;
pub const RESOLVE_IN_ROOT: u64 = 16;
pub const RESOLVE_CACHED: u64 = 32;

pub fn open<P: AsRef<CStr>>(pathname: P, flags: i32) -> Result<LocalFd, crate::SyscallError> {
    let pathname = pathname.as_ref();
    let mode = if flags & O_CREAT != 0 { 0o666 } else { 0 };
    openat2(AtFd::cwd(), pathname, &OpenHow::new(flags as u64, mode))
}

pub fn openat2<P: AsRef<CStr>>(
    dirfd: AtFd<'_>,
    pathname: P,
    how: &OpenHow,
) -> Result<LocalFd, crate::SyscallError> {
    let pathname = pathname.as_ref();
    let dirfd = dirfd.as_raw();
    // Force O_CLOEXEC to enforce the LocalFd invariant, regardless of what
    // the caller passed in the OpenHow flags.
    let mut how = *how;
    how.flags |= O_CLOEXEC as u64;
    // SAFETY: SYS_openat2 (437) is valid on Linux ≥5.6 x86_64. dirfd may be
    // AT_FDCWD (−100) or an open dirfd. pathname and how point to valid memory
    // and are only read by the kernel.
    crate::cvt(unsafe {
        libc::syscall(
            libc::SYS_openat2,
            dirfd as i64,
            pathname.as_ptr(),
            &raw const how,
            core::mem::size_of_val(&how),
        ) as isize
    })
    .map(|ret| {
        // SAFETY: O_CLOEXEC is forced above, satisfying the LocalFd invariant.
        unsafe { LocalFd::from_raw(ret as i32) }
    })
}
