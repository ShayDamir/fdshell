#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use fdshell_client::{TAG_MAX, send_fd};

fn socketpair() -> (i32, i32) {
    let mut fds = [0i32; 2];
    // SAFETY: `fds` has room for the two descriptors the call writes.
    let ret = unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) };
    assert_eq!(ret, 0, "socketpair failed");
    (fds[0], fds[1])
}

fn pipe() -> (i32, i32) {
    let mut fds = [0i32; 2];
    // SAFETY: `fds` has room for the two descriptors the call writes.
    let ret = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
    assert_eq!(ret, 0, "pipe2 failed");
    (fds[0], fds[1])
}

fn recv_one(peer: i32) -> (Vec<u8>, i32) {
    let mut data = vec![0u8; TAG_MAX];
    // SAFETY: `CMSG_SPACE(4)` returns the control space for one i32.
    let ctrl_len = unsafe { libc::CMSG_SPACE(core::mem::size_of::<i32>() as u32) as usize };
    let mut ctrl = vec![0u8; ctrl_len];
    let mut iov = libc::iovec {
        iov_base: data.as_mut_ptr().cast(),
        iov_len: data.len(),
    };
    let mut msg = libc::msghdr {
        msg_name: core::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &raw mut iov,
        msg_iovlen: 1,
        msg_control: ctrl.as_mut_ptr().cast(),
        msg_controllen: ctrl.len(),
        msg_flags: 0,
    };
    // SAFETY: `iov`, `ctrl`, and `msg` are valid stack/heap values for
    // this call; `peer` is an open Unix socket.
    let n = unsafe { libc::recvmsg(peer, &mut msg, 0) };
    assert!(n >= 0, "recvmsg failed");
    // SAFETY: `msg_control` was set from `ctrl` above and recvmsg filled
    // it; the first header, if any, is a valid cmsghdr in `ctrl`.
    let hdr = unsafe { libc::CMSG_FIRSTHDR(&msg) };
    assert!(!hdr.is_null(), "no control message received");
    // SAFETY: `hdr` is a valid header from recvmsg above.
    let (level, ctype) = unsafe { ((*hdr).cmsg_level, (*hdr).cmsg_type) };
    assert_eq!(level, libc::SOL_SOCKET);
    assert_eq!(ctype, libc::SCM_RIGHTS);
    // SAFETY: `CMSG_DATA` points past the header inside `ctrl`; the
    // sender attached exactly one i32 there.
    let received = unsafe { libc::CMSG_DATA(hdr).cast::<i32>().read() };
    data.truncate(n as usize);
    (data, received)
}

fn read_all(fd: i32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 64];
    loop {
        // SAFETY: `buf` is a valid writable buffer; `fd` is open.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        assert!(n >= 0, "read failed");
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n as usize]);
    }
    out
}

fn assert_open(fd: i32) {
    assert_ne!(
        // SAFETY: `fcntl` with F_GETFD only inspects the descriptor.
        unsafe { libc::fcntl(fd, libc::F_GETFD) },
        -1,
        "fd {fd} closed"
    );
}

#[test]
fn sends_tag_and_fd_and_keeps_source_open() {
    let (sock, peer) = socketpair();
    let (rd, wr) = pipe();
    // SAFETY: `wr` is an open pipe end; `buf` is a valid byte string.
    assert_eq!(unsafe { libc::write(wr, b"42".as_ptr().cast(), 2) }, 2);
    send_fd(sock, rd, b"hello").unwrap();
    assert_open(rd);
    // SAFETY: closing the local write end must not affect the received fd.
    unsafe { libc::close(wr) };
    let (data, received) = recv_one(peer);
    assert_eq!(data, b"hello\0");
    assert_eq!(read_all(received), b"42");
    assert_open(rd);
    // SAFETY: closing descriptors owned by this test.
    unsafe {
        libc::close(rd);
        libc::close(received);
        libc::close(sock);
        libc::close(peer);
    }
}

#[test]
fn duplicate_send_of_same_fd_delivers_twice() {
    let (sock, peer) = socketpair();
    let (rd, wr) = pipe();
    // SAFETY: `wr` is an open pipe end.
    assert_eq!(unsafe { libc::write(wr, b"x".as_ptr().cast(), 1) }, 1);
    send_fd(sock, rd, b"dup").unwrap();
    send_fd(sock, rd, b"dup").unwrap();
    assert_open(rd);
    let (data1, fd1) = recv_one(peer);
    let (data2, fd2) = recv_one(peer);
    assert_eq!(data1, b"dup\0");
    assert_eq!(data2, b"dup\0");
    // Close the write end so the shared description reaches EOF.
    // SAFETY: closing a descriptor owned by this test.
    unsafe { libc::close(wr) };
    // Both frames name the same pipe description, so its offset is
    // shared: the first read consumes "x", the second sees EOF.
    assert_eq!(read_all(fd1), b"x");
    assert_eq!(read_all(fd2), b"");
    // SAFETY: closing descriptors owned by this test.
    unsafe {
        libc::close(fd1);
        libc::close(fd2);
        libc::close(rd);
        libc::close(wr);
        libc::close(sock);
        libc::close(peer);
    }
}

#[test]
fn tag_at_max_sends() {
    let (sock, peer) = socketpair();
    let (rd, wr) = pipe();
    let tag = vec![b'a'; TAG_MAX - 1];
    send_fd(sock, rd, &tag).unwrap();
    let (data, received) = recv_one(peer);
    assert_eq!(data.len(), TAG_MAX);
    assert_eq!(data[..TAG_MAX - 1], tag);
    assert_eq!(data[TAG_MAX - 1], 0);
    // SAFETY: closing descriptors owned by this test.
    unsafe {
        libc::close(received);
        libc::close(rd);
        libc::close(wr);
        libc::close(sock);
        libc::close(peer);
    }
}
