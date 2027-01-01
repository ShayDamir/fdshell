// mutants: --include-test shellfd

use super::CmsgBuf;
use super::iovec::IoVec;
use crate::LocalFd;
use core::ffi::CStr;

impl LocalFd {
    pub fn send_fd<T: AsRef<CStr>>(&self, fd: &LocalFd, tag: T) -> Result<(), crate::SyscallError> {
        self.send_tag(tag, Some(fd))
    }

    /// Send the tag-only `ready` readiness frame: `ready\0`, no control
    /// message and no file descriptor.
    pub fn send_ready(&self) -> Result<(), crate::SyscallError> {
        self.send_tag(super::READY_TAG, None)
    }

    fn send_tag<T: AsRef<CStr>>(
        &self,
        tag: T,
        fd: Option<&LocalFd>,
    ) -> Result<(), crate::SyscallError> {
        if !super::capture_active() {
            return Err(crate::SyscallError::ENOENT("send_fd"));
        }
        let tag_bytes = tag.as_ref().to_bytes_with_nul();
        if tag_bytes.len() > super::TAG_MAX {
            return Err(crate::SyscallError::E2BIG("send_fd"));
        }
        let mut iov = IoVec::new(tag_bytes);
        let mut cmsg = CmsgBuf {
            hdr: libc::cmsghdr {
                // SAFETY: `CMSG_LEN(4)` is a const fn returning 20 on x86_64;
                // the result is stored, not dereferenced.
                cmsg_len: unsafe { libc::CMSG_LEN(core::mem::size_of::<i32>() as u32) as usize },
                cmsg_level: libc::SOL_SOCKET,
                cmsg_type: libc::SCM_RIGHTS,
            },
            fd: fd.map_or(0, LocalFd::as_raw),
        };
        let (msg_control, msg_controllen) = match fd {
            Some(_) => ((&raw mut cmsg).cast(), core::mem::size_of_val(&cmsg)),
            None => (core::ptr::null_mut(), 0),
        };
        let msg = libc::msghdr {
            msg_name: core::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: iov.as_mut_ptr(),
            msg_iovlen: 1,
            msg_control,
            msg_controllen,
            msg_flags: 0,
        };
        // SAFETY: `iov`, `cmsg`, and `msg` are valid stack-allocated values;
        // `sendmsg` only reads from them. `self` must be an open Unix socket.
        crate::cvt(unsafe { libc::sendmsg(self.as_raw(), &msg, 0) })?;
        Ok(())
    }
}
