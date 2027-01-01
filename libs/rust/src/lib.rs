use std::io;
use std::vec::Vec;

pub const PROTOCOL_VERSION: u32 = 1;

pub const TAG_MAX: usize = 4096;

mod env;

pub use env::{protocol_version, socket_fd};

#[repr(C)]
struct CmsgBuf {
    hdr: libc::cmsghdr,
    fd: libc::c_int,
}

/// Send one file descriptor over `sock` under `tag`.
///
/// The tag is sent as a NUL-terminated byte string, at most [`TAG_MAX`]
/// bytes including the NUL; a longer tag fails with `E2BIG` and a tag
/// containing a NUL byte with `EINVAL`. The source `fd` is duplicated
/// (close-on-exec, above 3) before sending, so the caller's descriptor
/// stays open and untouched and duplicates in a caller's fd list are
/// preserved. `sock` and `fd` must be open; the kernel answers `EBADF`
/// otherwise, and the underlying `errno` is preserved on failure.
pub fn send_fd(sock: i32, fd: i32, tag: &[u8]) -> io::Result<()> {
    if tag.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "tag contains a NUL byte",
        ));
    }
    if tag.len() + 1 > TAG_MAX {
        return Err(io::Error::from_raw_os_error(libc::E2BIG));
    }
    let dup = dup_cloexec(fd)?;
    let mut data = Vec::from(tag);
    data.push(0);
    // SAFETY: `iovec` is all integer/pointer fields, so zeroed is valid.
    let mut iov = unsafe { core::mem::zeroed::<libc::iovec>() };
    iov.iov_base = data.as_ptr().cast_mut().cast();
    iov.iov_len = data.len();
    // SAFETY: `cmsghdr` and `c_int` are all integer fields, so zeroed is valid.
    let mut cmsg = unsafe { core::mem::zeroed::<CmsgBuf>() };
    // SAFETY: `CMSG_LEN(4)` is a const fn returning the size of a cmsghdr
    // plus one i32; the result is stored, not dereferenced.
    cmsg.hdr.cmsg_len = unsafe { libc::CMSG_LEN(core::mem::size_of::<i32>() as u32) as usize };
    cmsg.hdr.cmsg_level = libc::SOL_SOCKET;
    cmsg.hdr.cmsg_type = libc::SCM_RIGHTS;
    cmsg.fd = dup;
    // SAFETY: `msghdr` is all integer/pointer fields, so zeroed is valid.
    let mut msg = unsafe { core::mem::zeroed::<libc::msghdr>() };
    msg.msg_iov = &raw mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = (&raw mut cmsg).cast();
    msg.msg_controllen = core::mem::size_of_val(&cmsg);
    // SAFETY: `iov`, `cmsg`, and `msg` are valid stack-allocated values;
    // `sendmsg` only reads from them. `sock` and `dup` are open fds.
    let ret = unsafe { libc::sendmsg(sock, &msg, 0) };
    let send_err = (ret == -1).then(io::Error::last_os_error);
    // SAFETY: `dup` was returned by `dup_cloexec` above and is owned here.
    let _ = unsafe { libc::close(dup) };
    send_err.map_or(Ok(()), Err)
}

fn dup_cloexec(fd: i32) -> io::Result<i32> {
    // SAFETY: `fd` is an open fd by the caller's contract; `fcntl` on an
    // invalid fd safely returns -1/EBADF, reported as `last_os_error`.
    let dup = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if dup == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(dup)
}

#[cfg(test)]
mod tests;
