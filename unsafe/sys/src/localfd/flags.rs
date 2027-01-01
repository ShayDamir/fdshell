use crate::fcntl::{F_GETFL, F_SETFL, O_NONBLOCK};
use crate::{LocalFd, SyscallError, cvt};

impl LocalFd {
    /// Clear `O_NONBLOCK` on this fd, idempotently. Changes only the
    /// status flags, not `FD_CLOEXEC`. LESSONS: "Clearing O_NONBLOCK
    /// with F_SETFL keeps SOCK_CLOEXEC".
    pub fn set_blocking(&self) -> Result<(), SyscallError> {
        // SAFETY: `self.0` is a valid open fd; `F_GETFL` on an invalid
        // fd safely returns -1/EBADF, handled by `cvt`.
        let flags = cvt(unsafe { libc::fcntl(self.0, F_GETFL) as isize })?;
        if flags & O_NONBLOCK as isize == 0 {
            return Ok(());
        }
        // SAFETY: `self.0` is a valid fd (just queried above); `F_SETFL`
        // with the non-blocking bit cleared changes only status flags.
        cvt(unsafe { libc::fcntl(self.0, F_SETFL, flags & !(O_NONBLOCK as isize)) as isize })?;
        Ok(())
    }
}
