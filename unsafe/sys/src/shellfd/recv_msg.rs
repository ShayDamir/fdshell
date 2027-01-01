// mutants: --include-test shellfd
use error_stack::{Report, ResultExt, bail, ensure};

use super::Received;
use super::iovec::IoVecMut;
use crate::LocalFd;
use core::ffi::CStr;

mod ctrl;

#[repr(align(8))]
struct CtrlBuf([u8; 64]);

impl LocalFd {
    pub fn recv_msg<'a>(
        &self,
        tag: &'a mut [u8],
        expected_pid: crate::Pid,
    ) -> Result<Received<'a>, Report<crate::RecvFdError>> {
        let mut extra = [0u8; 1];
        // SCM_RIGHTS (1 fd: 24 B) + SCM_CREDENTIALS (1 ucred: 32 B) = 56 B
        let mut ctrl_buf = CtrlBuf([0; 64]);
        let mut iovs = [IoVecMut::new(tag), IoVecMut::new(&mut extra)];
        let mut msg = libc::msghdr {
            msg_name: core::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: iovs.as_mut_ptr().cast(),
            msg_iovlen: 2,
            msg_control: ctrl_buf.0.as_mut_ptr().cast(),
            msg_controllen: ctrl_buf.0.len(),
            msg_flags: 0,
        };
        // SAFETY: `self` is a valid open socket; `msg` and `ctrl_buf`
        // are valid stack allocations; `recvmsg` with invalid pointers
        // returns -1/EFAULT, caught by `cvt`.
        // `EAGAIN` on a non-blocking socket means a sender may still send;
        // only a zero-length read or another error is a closed peer.
        let n = match crate::cvt(unsafe {
            libc::recvmsg(self.as_raw(), &mut msg, libc::MSG_CMSG_CLOEXEC)
        }) {
            Ok(n) => n as usize,
            Err(crate::SyscallError::EAGAIN(_)) => bail!(crate::RecvFdError::WouldBlock),
            Err(_) => bail!(crate::RecvFdError::Closed),
        };

        ensure!(n > 0, crate::RecvFdError::Closed);
        ensure!(
            msg.msg_flags & libc::MSG_CTRUNC == 0,
            crate::RecvFdError::CtrlTruncated
        );
        let (got_fd, got_pid) = ctrl::scan_ctrl(&msg)?;

        // Raw-bytes check, before any tag parse: a `ready\0` prefix is
        // the tag-only frame, while every other no-fd frame stays `NoFd`,
        // even one without a NUL (the `NoFd`-before-`TagNotNul`
        // precedence). `SOCK_STREAM` does not preserve boundaries for a
        // frame with no control message, so a `ready` queued just before
        // an fd frame can arrive coalesced in one `recvmsg`; the fd
        // frame's tag then follows the `ready\0` prefix and is parsed
        // after it (the `ready` itself is absorbed, as capture tolerates
        // it).
        let ready_len = super::READY_TAG.to_bytes_with_nul().len();
        let ready_prefix = n >= ready_len
            && tag
                .get(..ready_len)
                .is_some_and(|s| s == super::READY_TAG.to_bytes_with_nul());
        ensure!(got_fd.is_some() || ready_prefix, crate::RecvFdError::NoFd);
        if let Some(pid) = got_pid
            && pid != expected_pid.as_raw()
        {
            bail!(crate::RecvFdError::PidMismatch(pid, expected_pid.as_raw()));
        }

        let tag_slice = if got_fd.is_none() {
            tag.get(..ready_len)
        } else if ready_prefix && n > ready_len {
            tag.get(ready_len..n)
        } else {
            tag.get(..n)
        }
        .ok_or(crate::RecvFdError::TagTooLong)?;
        let tag_cstr =
            CStr::from_bytes_with_nul(tag_slice).change_context(crate::RecvFdError::TagNotNul)?;
        match got_fd {
            Some(fd) => Ok(Received::Fd(fd, tag_cstr)),
            None => Ok(Received::TagOnly(tag_cstr)),
        }
    }
}
