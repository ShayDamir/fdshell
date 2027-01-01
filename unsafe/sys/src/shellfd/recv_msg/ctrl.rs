// mutants: --include-test shellfd
use error_stack::{Report, ResultExt, ensure};

use crate::LocalFd;

/// Scan the control messages of a received frame: adopt the first
/// `SCM_RIGHTS` fd and collect the `SCM_CREDENTIALS` pid, if any.
pub(super) fn scan_ctrl(
    msg: &libc::msghdr,
) -> Result<(Option<LocalFd>, Option<i32>), Report<crate::RecvFdError>> {
    let mut got_fd: Option<LocalFd> = None;
    let mut got_pid = None;

    // SAFETY: `CMSG_FIRSTHDR` returns a pointer into the control
    // buffer (valid allocation), or null if no messages.
    let mut cmsg = unsafe { libc::CMSG_FIRSTHDR(msg) };
    while !cmsg.is_null() {
        // SAFETY: `cmsg` is non-null, returned by `CMSG_FIRSTHDR`/
        // `CMSG_NXTHDR`; the pointer is valid for a `cmsghdr`.
        let level = unsafe { (*cmsg).cmsg_level };
        // SAFETY: same pointer validity as above.
        let ctype = unsafe { (*cmsg).cmsg_type };
        if (level, ctype) == (libc::SOL_SOCKET, libc::SCM_RIGHTS) {
            got_fd = take_rights(cmsg)?;
        } else if (level, ctype) == (libc::SOL_SOCKET, libc::SCM_CREDENTIALS) {
            // SAFETY: `cmsg` is a valid `cmsghdr` pointer.
            let payload = (unsafe { (*cmsg).cmsg_len } as usize)
                .saturating_sub(core::mem::size_of::<libc::cmsghdr>());
            ensure!(
                payload >= core::mem::size_of::<libc::ucred>(),
                crate::RecvFdError::Never
            );
            // SAFETY: `cmsg` is a valid `cmsghdr` with `SCM_CREDENTIALS`;
            // the kernel always provides a full `ucred`.
            let cred = unsafe { &*libc::CMSG_DATA(cmsg).cast::<libc::ucred>() };
            got_pid = Some(cred.pid);
        }
        // SAFETY: `msg` and `cmsg` are valid pointers; `CMSG_NXTHDR`
        // returns null at end or on malformed data (safe).
        cmsg = unsafe { libc::CMSG_NXTHDR(msg, cmsg) };
    }
    Ok((got_fd, got_pid))
}

/// Handle an `SCM_RIGHTS` cmsg: adopt the first fd as a `LocalFd` and
/// close any further fds carried in the same message.
fn take_rights(cmsg: *const libc::cmsghdr) -> Result<Option<LocalFd>, Report<crate::RecvFdError>> {
    // SAFETY: `cmsg` is a valid `cmsghdr`; `CMSG_DATA` is valid for
    // `cmsg_len` bytes and 8-byte aligned, satisfying i32's alignment.
    let nfds = (unsafe { (*cmsg).cmsg_len }.saturating_sub(core::mem::size_of::<libc::cmsghdr>()))
        / core::mem::size_of::<i32>();
    // SAFETY: pointer is valid for `nfds` i32s within the `CMSG_DATA` region.
    let fds = unsafe { core::slice::from_raw_parts(libc::CMSG_DATA(cmsg).cast::<i32>(), nfds) };
    let Some((first, rest)) = fds.split_first() else {
        return Ok(None);
    };
    // SAFETY: `first` comes from kernel `SCM_RIGHTS`;
    // `MSG_CMSG_CLOEXEC` was set on `recvmsg`.
    let fd = unsafe { LocalFd::from_raw(*first) };
    for &raw_fd in rest {
        // SAFETY: `raw_fd` is a valid fd from the kernel; close is safe.
        crate::cvt(unsafe { libc::close(raw_fd) as isize })
            .change_context(crate::RecvFdError::Never)?;
    }
    Ok(Some(fd))
}
