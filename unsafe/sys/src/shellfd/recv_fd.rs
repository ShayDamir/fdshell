// mutants: --include-test shellfd
use error_stack::{Report, bail};

use super::Received;
use crate::LocalFd;
use core::ffi::CStr;

impl LocalFd {
    /// Receive one tagged fd frame. Tag-only frames (the `ready`
    /// readiness frame) are not fds: they answer `NoFd`, as do all
    /// other no-fd frames.
    pub fn recv_fd<'a>(
        &self,
        tag: &'a mut [u8],
        expected_pid: crate::Pid,
    ) -> Result<(LocalFd, &'a CStr), Report<crate::RecvFdError>> {
        match self.recv_msg(tag, expected_pid)? {
            Received::Fd(fd, tag) => Ok((fd, tag)),
            Received::TagOnly(_) => bail!(crate::RecvFdError::NoFd),
        }
    }
}
