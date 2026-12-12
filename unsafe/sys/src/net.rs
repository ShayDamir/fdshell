// mutants: -C --test -C net -C --test -C shellfd -C --test -C sockets -- -E 'binary(net) | binary(shellfd) | binary(sockets)'

mod accept;
mod addr;
mod bind;
mod cmsg;
mod connect;
mod getsockname;
mod listen;
mod recvmsg;
mod sendmsg;
mod socket;

pub use cmsg::MAX_FDS;
pub use getsockname::SockName;
pub use recvmsg::Msg;
pub use socket::socket;

pub use libc::{AF_INET, AF_UNIX, SOCK_DGRAM, SOCK_STREAM};

use crate::{LocalFd, cvt};

impl LocalFd {
    pub fn set_passcred(&self) -> Result<(), crate::SyscallError> {
        let val: libc::c_int = 1;
        // SAFETY: `self` is a valid open socket. `SO_PASSCRED` enables
        // `SCM_CREDENTIALS` delivery, which the kernel always provides
        // truthfully — the sender cannot spoof credentials.
        cvt(unsafe {
            libc::setsockopt(
                self.as_raw(),
                libc::SOL_SOCKET,
                libc::SO_PASSCRED,
                (&raw const val).cast(),
                core::mem::size_of_val(&val) as libc::socklen_t,
            ) as isize
        })?;
        Ok(())
    }

    /// Enable `SO_REUSEADDR` so a server may rebind a port its own
    /// actively-closed connection left in `TIME_WAIT`. Must be set **before**
    /// `bind`; it does not free a port a live listener holds.
    pub fn set_reuseaddr(&self) -> Result<(), crate::SyscallError> {
        let val: libc::c_int = 1;
        // SAFETY: `self` is a valid open socket. `SO_REUSEADDR` lets the
        // kernel rebind a `TIME_WAIT` local address; the option is advisory
        // to `bind` and never steals a live listener's port.
        cvt(unsafe {
            libc::setsockopt(
                self.as_raw(),
                libc::SOL_SOCKET,
                libc::SO_REUSEADDR,
                (&raw const val).cast(),
                core::mem::size_of_val(&val) as libc::socklen_t,
            ) as isize
        })?;
        Ok(())
    }
}

pub fn socketpair_with_passcred() -> Result<(LocalFd, LocalFd), crate::SyscallError> {
    let (a, b) = socketpair()?;
    a.set_passcred()?;
    Ok((a, b))
}

pub fn socketpair() -> Result<(LocalFd, LocalFd), crate::SyscallError> {
    let mut pair = [0i32; 2];
    // SAFETY: `pair` is a valid mutable reference to 2 `i32`s; `socketpair` writes
    // exactly 2 fds into it. Invalid input is handled by `cvt`.
    crate::cvt(unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_STREAM + libc::SOCK_CLOEXEC + libc::SOCK_NONBLOCK,
            0,
            pair.as_mut_ptr(),
        ) as isize
    })?;
    let [a, b] = pair;
    // SAFETY: both fds have CLOEXEC set by `SOCK_CLOEXEC`.
    let (a, b) = unsafe { (LocalFd::from_raw(a), LocalFd::from_raw(b)) };
    Ok((a, b))
}
