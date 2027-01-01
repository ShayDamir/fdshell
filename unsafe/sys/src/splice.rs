// mutants: --include-test splice
use crate::{LocalFd, SyscallError, cvt};

pub use libc::SPLICE_F_MORE;
pub use libc::SPLICE_F_MOVE;
pub use libc::SPLICE_F_NONBLOCK;

impl LocalFd {
    /// Zero-copy `splice(2)`: move up to `count` bytes from `self` to `out`
    /// through a pipe, using and advancing each fd's current position.
    /// Returns the number of bytes moved (`0` means no data moved). At
    /// least one of the two fds must be a pipe; a short return is normal
    /// (the pipe filled or the input drained), so the caller loops.
    pub fn splice_to(
        &self,
        out: &LocalFd,
        count: usize,
        flags: u32,
    ) -> Result<usize, SyscallError> {
        // NULL offsets: the kernel uses and advances each fd's position.
        // SAFETY: `self` and `out` are valid open fds; `splice` reads only
        // the fd numbers and scalar arguments, no memory is dereferenced.
        cvt(unsafe {
            libc::splice(
                self.as_raw(),
                core::ptr::null_mut(),
                out.as_raw(),
                core::ptr::null_mut(),
                count,
                flags,
            ) as isize
        })
        .map(|n| n as usize)
    }
}
