// mutants: --include-test sendfile
use crate::{LocalFd, SyscallError, cvt};

impl LocalFd {
    /// Zero-copy `sendfile(2)`: send up to `count` bytes from the regular
    /// file open on `self` to the socket open on `out`, using and
    /// advancing the file's current position. Returns the number of bytes
    /// sent (`0` means EOF); a short return is normal, so the caller loops.
    pub fn sendfile_to(&self, out: &LocalFd, count: usize) -> Result<usize, SyscallError> {
        // The kernel argument order is `(out, in)` — the opposite of the
        // receiver-first shape of the other `*_to` helpers. A NULL offset
        // uses and advances the input file's current position.
        // SAFETY: `self` and `out` are valid open fds; `sendfile` reads
        // only the fd numbers and scalar arguments, no memory is
        // dereferenced.
        cvt(unsafe {
            libc::sendfile(out.as_raw(), self.as_raw(), core::ptr::null_mut(), count) as isize
        })
        .map(|n| n as usize)
    }
}
