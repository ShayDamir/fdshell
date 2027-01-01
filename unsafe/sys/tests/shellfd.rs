#![allow(clippy::unwrap_used, clippy::expect_used)]

use sys::Pid;
use sys::SyscallError;
use sys::net::socketpair;
use sys::pipe::pipe2;
use sys::shellfd::{Received, RecvFdError, TAG_MAX, set_capture_active};

#[repr(C)]
struct CmsgBuf {
    hdr: libc::cmsghdr,
    fd: libc::c_int,
}

fn send_raw_msg(fd: i32, tag_bytes: &[u8], send_fd: i32) -> Result<(), SyscallError> {
    let mut iov = libc::iovec {
        iov_base: tag_bytes.as_ptr().cast_mut().cast(),
        iov_len: tag_bytes.len(),
    };
    let mut cmsg = CmsgBuf {
        hdr: libc::cmsghdr {
            // SAFETY: `CMSG_LEN(4)` returns the size of a cmsghdr + one i32,
            // always valid on x86_64 Linux.
            cmsg_len: unsafe { libc::CMSG_LEN(core::mem::size_of::<i32>() as u32) as usize },
            cmsg_level: libc::SOL_SOCKET,
            cmsg_type: libc::SCM_RIGHTS,
        },
        fd: send_fd,
    };
    let msg = libc::msghdr {
        msg_name: core::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &raw mut iov,
        msg_iovlen: 1,
        msg_control: (&raw mut cmsg).cast(),
        msg_controllen: core::mem::size_of_val(&cmsg),
        msg_flags: 0,
    };
    // SAFETY: `iov`, `cmsg`, `msg` are valid stack-local values; `fd` is a
    // connected Unix socket; `send_fd` is a valid open fd.
    if unsafe { libc::sendmsg(fd, &msg, 0) } == -1 {
        // SAFETY: `__errno_location()` returns a valid pointer to thread-local errno.
        return Err(unsafe {
            SyscallError::Other {
                errno: *libc::__errno_location(),
                syscall: "sendmsg",
            }
        });
    }
    Ok(())
}

#[repr(C)]
struct CmsgBuf2 {
    hdr: libc::cmsghdr,
    fds: [libc::c_int; 2],
}

fn send_raw_two_fds(fd: i32, tag_bytes: &[u8], fd1: i32, fd2: i32) -> Result<(), SyscallError> {
    let mut iov = libc::iovec {
        iov_base: tag_bytes.as_ptr().cast_mut().cast(),
        iov_len: tag_bytes.len(),
    };
    let mut cmsg = CmsgBuf2 {
        hdr: libc::cmsghdr {
            // SAFETY: `CMSG_LEN(8)` returns the size of a cmsghdr + two i32s,
            // always valid on x86_64 Linux.
            cmsg_len: unsafe { libc::CMSG_LEN(2 * core::mem::size_of::<i32>() as u32) as usize },
            cmsg_level: libc::SOL_SOCKET,
            cmsg_type: libc::SCM_RIGHTS,
        },
        fds: [fd1, fd2],
    };
    let msg = libc::msghdr {
        msg_name: core::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &raw mut iov,
        msg_iovlen: 1,
        msg_control: (&raw mut cmsg).cast(),
        msg_controllen: core::mem::size_of_val(&cmsg),
        msg_flags: 0,
    };
    // SAFETY: `iov`, `cmsg`, `msg` are valid stack-local values; `fd` is a
    // connected Unix socket; `fd1` and `fd2` are valid open fds.
    if unsafe { libc::sendmsg(fd, &msg, 0) } == -1 {
        // SAFETY: `__errno_location()` returns a valid pointer to thread-local errno.
        return Err(unsafe {
            SyscallError::Other {
                errno: *libc::__errno_location(),
                syscall: "sendmsg",
            }
        });
    }
    Ok(())
}

fn fork_test(f: fn() -> Result<(), SyscallError>) -> Result<(), SyscallError> {
    // SAFETY: child inherits a copy of the fd table; parent waits for it.
    let pid = unsafe { libc::fork() };
    if pid == -1 {
        // SAFETY: `__errno_location()` returns a valid pointer to thread-local errno.
        return Err(unsafe {
            SyscallError::Other {
                errno: *libc::__errno_location(),
                syscall: "fork",
            }
        });
    }
    if pid == 0 {
        let code = match &f() {
            Ok(()) => 0,
            Err(e) => e.errno(),
        };
        sys::exit(code);
    }
    let mut status = 0i32;
    // SAFETY: waitpid for our direct child blocks until it exits.
    unsafe { libc::waitpid(pid, &mut status, 0) };
    if libc::WIFEXITED(status) {
        let code = libc::WEXITSTATUS(status);
        if code == 0 {
            Ok(())
        } else {
            Err(SyscallError::Other {
                errno: code as i32,
                syscall: "fork_test",
            })
        }
    } else if libc::WIFSIGNALED(status) {
        panic!("test child killed by signal {}", libc::WTERMSIG(status));
    } else {
        panic!("test child terminated unexpectedly");
    }
}

#[test]
fn test_send_recv_fd() -> Result<(), SyscallError> {
    fork_test(|| {
        let (shell_a, shell_b) = socketpair()?;
        shell_a.verify().expect("fd must have CLOEXEC");
        shell_b.verify().expect("fd must have CLOEXEC");
        let receiver = shell_b;
        set_capture_active(true);

        shell_a.export()?;
        let shell_sock = shell_a.try_clone()?;
        drop(shell_a);
        // shell_b stays open — it's the receive end of shell_sock

        let (test_a, test_b) = socketpair()?;
        test_a.verify().expect("fd must have CLOEXEC");
        test_b.verify().expect("fd must have CLOEXEC");
        shell_sock.send_fd(&test_a, c"test")?;
        drop(test_a);
        test_b.write(b"42")?;
        drop(test_b);

        let mut tag = [0u8; TAG_MAX];
        let (test_fd, _tag) = receiver
            .recv_fd(&mut tag, Pid::from_raw(std::process::id() as i32))
            .expect("recv_fd should succeed");
        test_fd.verify().expect("fd must have CLOEXEC");

        let mut buf = [0u8; 8];
        assert_eq!(test_fd.read(&mut buf)?, 2);
        assert_eq!(&buf[..2], b"42");
        assert_eq!(test_fd.read(&mut buf)?, 0);

        drop(test_fd);
        drop(receiver);
        Ok(())
    })
}

#[test]
fn test_recv_fd_keeps_first_closes_rest() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    let (rd1, wr1) = pipe2(0)?;
    rd1.verify().expect("fd must have CLOEXEC");
    wr1.verify().expect("fd must have CLOEXEC");
    let (rd2, wr2) = pipe2(0)?;
    rd2.verify().expect("fd must have CLOEXEC");
    wr2.verify().expect("fd must have CLOEXEC");

    send_raw_two_fds(a.as_raw(), b"multi\0", wr1.as_raw(), wr2.as_raw())?;
    drop(wr1);
    drop(wr2);

    let mut buf = [0u8; TAG_MAX];
    let (kept, _tag) = b
        .recv_fd(&mut buf, Pid::from_raw(0))
        .expect("recv_fd should succeed");
    kept.verify().expect("fd must have CLOEXEC");

    kept.write(b"hi")?;
    let mut out = [0u8; 2];
    assert_eq!(rd1.read(&mut out)?, 2);
    assert_eq!(&out[..2], b"hi");
    drop(kept);
    assert_eq!(rd1.read(&mut out)?, 0);

    let mut pfd = libc::pollfd {
        fd: rd2.as_raw(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `pfd` is a valid pollfd with an open fd; the timeout bounds the call.
    let n = unsafe { libc::poll(&mut pfd, 1, 500) };
    assert!(
        n > 0 && (pfd.revents & (libc::POLLIN | libc::POLLHUP)) != 0,
        "second fd leaked: read end still open"
    );
    assert_eq!(rd2.read(&mut out)?, 0);

    drop(rd1);
    drop(rd2);
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_truncated() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    let (dummy_rd, dummy_wr) = pipe2(0)?;
    dummy_rd.verify().expect("fd must have CLOEXEC");
    dummy_wr.verify().expect("fd must have CLOEXEC");

    let tag = [b'x'; 2 * TAG_MAX];
    send_raw_msg(a.as_raw(), &tag, dummy_wr.as_raw())?;
    drop(dummy_wr);

    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::TagTooLong) => {}
        _other => panic!("expected TagTooLong"),
    }

    drop(dummy_rd);
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_exact_size_no_null() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    let (dummy_rd, dummy_wr) = pipe2(0)?;
    dummy_rd.verify().expect("fd must have CLOEXEC");
    dummy_wr.verify().expect("fd must have CLOEXEC");

    let tag = [b'x'; TAG_MAX];
    send_raw_msg(a.as_raw(), &tag, dummy_wr.as_raw())?;
    drop(dummy_wr);

    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::TagNotNul) => {}
        _other => panic!("expected TagNotNul"),
    }

    drop(dummy_rd);
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_short_no_null() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    let (dummy_rd, dummy_wr) = pipe2(0)?;
    dummy_rd.verify().expect("fd must have CLOEXEC");
    dummy_wr.verify().expect("fd must have CLOEXEC");

    send_raw_msg(a.as_raw(), b"abc", dummy_wr.as_raw())?;
    drop(dummy_wr);

    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::TagNotNul) => {}
        _other => panic!("expected TagNotNul"),
    }

    drop(dummy_rd);
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_interior_null() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    let (dummy_rd, dummy_wr) = pipe2(0)?;
    dummy_rd.verify().expect("fd must have CLOEXEC");
    dummy_wr.verify().expect("fd must have CLOEXEC");

    send_raw_msg(a.as_raw(), b"abc\0fde\0", dummy_wr.as_raw())?;
    drop(dummy_wr);

    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::TagNotNul) => {}
        _other => panic!("expected TagNotNul"),
    }

    drop(dummy_rd);
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_truncated_creds() -> Result<(), SyscallError> {
    // The kernel rejects truncated SCM_CREDENTIALS at send time (EINVAL).
    // This test verifies that behavior and documents the missing cmsg_len
    // check as a defense-in-depth concern in recv_fd.
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    b.set_passcred()?;
    let (dummy_rd, mut dummy_wr) = pipe2(0)?;
    dummy_rd.verify().expect("fd must have CLOEXEC");
    dummy_wr.verify().expect("fd must have CLOEXEC");

    // SAFETY: `CMSG_SPACE(0)` returns the minimum space for a control
    // message header, a valid constant on x86_64 Linux.
    let truncated = unsafe { libc::CMSG_SPACE(0) as usize };
    let mut ctrl = vec![0u8; truncated];
    // SAFETY: `ctrl` has `truncated` bytes, enough for `cmsghdr`.
    let cmsg = unsafe { &mut *ctrl.as_mut_ptr().cast::<libc::cmsghdr>() };
    // SAFETY: `CMSG_LEN(0)` is valid on x86_64 Linux; stored, not dereferenced.
    cmsg.cmsg_len = unsafe { libc::CMSG_LEN(0) as usize };
    cmsg.cmsg_level = libc::SOL_SOCKET;
    cmsg.cmsg_type = libc::SCM_CREDENTIALS;

    let mut iov = libc::iovec {
        iov_base: (&raw mut dummy_wr).cast(),
        iov_len: 1,
    };
    let msg = libc::msghdr {
        msg_name: core::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &raw mut iov,
        msg_iovlen: 1,
        msg_control: ctrl.as_mut_ptr().cast(),
        msg_controllen: truncated,
        msg_flags: 0,
    };
    // SAFETY: `msg` and `ctrl` are valid stack allocations; `a` is a
    // connected Unix socket. Kernel rejects truncated creds — this
    // is expected.
    let ret = unsafe { libc::sendmsg(a.as_raw(), &msg, 0) };
    drop(dummy_wr);

    assert_eq!(ret, -1);
    // SAFETY: `__errno_location()` returns a valid pointer to thread-local errno.
    let _e = unsafe { *libc::__errno_location() };

    drop(dummy_rd);
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_null_at_end_of_buffer() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    let (dummy_rd, dummy_wr) = pipe2(0)?;
    dummy_rd.verify().expect("fd must have CLOEXEC");
    dummy_wr.verify().expect("fd must have CLOEXEC");

    let mut tag = vec![b'x'; TAG_MAX - 1];
    tag.push(0);
    tag.extend_from_slice(b"rd\0");
    send_raw_msg(a.as_raw(), &tag, dummy_wr.as_raw())?;
    drop(dummy_wr);

    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::TagTooLong) => {}
        _other => panic!("expected TagTooLong"),
    }

    drop(dummy_rd);
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_pid_mismatch() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    b.set_passcred()?;
    let (dummy_rd, dummy_wr) = pipe2(0)?;
    dummy_rd.verify().expect("fd must have CLOEXEC");
    dummy_wr.verify().expect("fd must have CLOEXEC");

    let (fd_a, fd_b) = socketpair()?;
    fd_a.verify().expect("fd must have CLOEXEC");
    fd_b.verify().expect("fd must have CLOEXEC");
    send_raw_msg(a.as_raw(), b"test", fd_a.as_raw())?;
    drop(fd_a);
    drop(fd_b);

    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::PidMismatch(_, _)) => {}
        _other => panic!("expected PidMismatch"),
    }

    drop(dummy_rd);
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_no_fd() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    b.set_passcred()?;

    // Send a message without SCM_RIGHTS (msg_controllen == 0) to trigger NoFd.
    let mut iov = libc::iovec {
        iov_base: b"test".as_ptr().cast_mut().cast(),
        iov_len: 4,
    };
    let msg = libc::msghdr {
        msg_name: core::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &raw mut iov,
        msg_iovlen: 1,
        msg_control: core::ptr::null_mut(),
        msg_controllen: 0,
        msg_flags: 0,
    };
    // SAFETY: `msg` is a valid stack-allocated msghdr with valid iovec; `sendmsg`
    // only reads from it. `a` is a valid open socket from socketpair().
    sys::cvt(unsafe { libc::sendmsg(a.as_raw(), &msg, 0) })?;

    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(std::process::id() as i32)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::NoFd) => {}
        _other => panic!("expected NoFd"),
    }

    drop(a);
    drop(b);
    Ok(())
}

fn send_raw_tag_only(fd: i32, tag_bytes: &[u8]) -> Result<(), SyscallError> {
    let mut iov = libc::iovec {
        iov_base: tag_bytes.as_ptr().cast_mut().cast(),
        iov_len: tag_bytes.len(),
    };
    let msg = libc::msghdr {
        msg_name: core::ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &raw mut iov,
        msg_iovlen: 1,
        msg_control: core::ptr::null_mut(),
        msg_controllen: 0,
        msg_flags: 0,
    };
    // SAFETY: `msg` and `iov` are valid stack-local values; `fd` is a
    // connected Unix socket; `sendmsg` only reads from them.
    sys::cvt(unsafe { libc::sendmsg(fd, &msg, 0) }).map(|_| ())
}

#[test]
fn test_send_ready_recv_msg_tag_only() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    set_capture_active(true);
    a.send_ready()?;
    set_capture_active(false);
    let mut buf = [0u8; TAG_MAX];
    match b.recv_msg(&mut buf, Pid::from_raw(0)) {
        Ok(Received::TagOnly(tag)) => assert_eq!(tag.to_bytes(), b"ready"),
        _other => panic!("expected TagOnly ready"),
    }
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_msg_raw_ready_tag_only() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    send_raw_tag_only(a.as_raw(), b"ready\0")?;
    let mut buf = [0u8; TAG_MAX];
    match b.recv_msg(&mut buf, Pid::from_raw(0)) {
        Ok(Received::TagOnly(tag)) => assert_eq!(tag.to_bytes(), b"ready"),
        _other => panic!("expected TagOnly ready"),
    }
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_msg_ready_pid_mismatch() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    b.set_passcred()?;
    send_raw_tag_only(a.as_raw(), b"ready\0")?;
    let mut buf = [0u8; TAG_MAX];
    match b.recv_msg(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::PidMismatch(_, _)) => {}
        _other => panic!("expected PidMismatch"),
    }
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_ready_is_no_fd() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    set_capture_active(true);
    a.send_ready()?;
    set_capture_active(false);
    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(std::process::id() as i32)) {
        Err(e) if matches!(*e.current_context(), RecvFdError::NoFd) => {}
        _other => panic!("expected NoFd"),
    }
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_send_ready_then_send_fd_in_order_via_recv_msg() -> Result<(), SyscallError> {
    // Receive between the sends: a tag-only frame has no control
    // message, so `SOCK_STREAM` does not guarantee its boundary once
    // the next frame is already queued (see the coalesced test below).
    let (a, b) = socketpair()?;
    set_capture_active(true);
    a.send_ready()?;
    let mut buf = [0u8; TAG_MAX];
    match b.recv_msg(&mut buf, Pid::from_raw(0)) {
        Ok(Received::TagOnly(tag)) => assert_eq!(tag.to_bytes(), b"ready"),
        _other => panic!("expected TagOnly ready first"),
    }
    let (test_a, _test_b) = socketpair()?;
    a.send_fd(&test_a, c"openat2")?;
    set_capture_active(false);
    drop(test_a);
    match b.recv_msg(&mut buf, Pid::from_raw(0)) {
        Ok(Received::Fd(_fd, tag)) => assert_eq!(tag.to_bytes(), b"openat2"),
        _other => panic!("expected Fd openat2 second"),
    }
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_send_ready_then_send_fd_coalesced_returns_fd() -> Result<(), SyscallError> {
    // Both queued before the first receive: one `recvmsg` can return
    // `ready\0openat2\0` with the fd. The `ready` prefix is absorbed
    // and the fd frame's tag is parsed after it.
    let (a, b) = socketpair()?;
    set_capture_active(true);
    a.send_ready()?;
    let (test_a, _test_b) = socketpair()?;
    a.send_fd(&test_a, c"openat2")?;
    set_capture_active(false);
    drop(test_a);
    let mut buf = [0u8; TAG_MAX];
    match b.recv_msg(&mut buf, Pid::from_raw(0)) {
        Ok(Received::Fd(_fd, tag)) => assert_eq!(tag.to_bytes(), b"openat2"),
        _other => panic!("expected coalesced Fd openat2"),
    }
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_send_ready_requires_capture_active() -> Result<(), SyscallError> {
    let (a, _b) = socketpair()?;
    set_capture_active(false);
    assert!(matches!(a.send_ready(), Err(SyscallError::ENOENT(_))));
    Ok(())
}

#[test]
fn test_send_fd_requires_capture_active() -> Result<(), SyscallError> {
    let (a, _b) = socketpair()?;
    let (fd_a, _fd_b) = socketpair()?;
    set_capture_active(false);
    // Without capture enabled, send_fd must refuse to send.
    assert!(matches!(
        a.send_fd(&fd_a, c"tag"),
        Err(SyscallError::ENOENT(_))
    ));
    Ok(())
}

#[test]
fn test_send_fd_tag_at_max_proceeds() -> Result<(), SyscallError> {
    let (a, _b) = socketpair()?;
    let (fd_a, _fd_b) = socketpair()?;
    set_capture_active(true);
    // TAG_MAX data bytes would overflow; TAG_MAX - 1 data bytes + NUL == TAG_MAX is allowed.
    let tag = std::ffi::CString::new(vec![b'a'; TAG_MAX - 1]).unwrap();
    a.send_fd(&fd_a, &tag)?;
    set_capture_active(false);
    Ok(())
}

#[test]
fn test_send_fd_tag_over_max_is_e2big() -> Result<(), SyscallError> {
    let (a, _b) = socketpair()?;
    let (fd_a, _fd_b) = socketpair()?;
    set_capture_active(true);
    // TAG_MAX data bytes + NUL == TAG_MAX + 1 exceeds the limit.
    let tag = std::ffi::CString::new(vec![b'a'; TAG_MAX]).unwrap();
    let err = a.send_fd(&fd_a, &tag).unwrap_err();
    assert!(matches!(err, SyscallError::E2BIG(_)));
    set_capture_active(false);
    Ok(())
}

#[test]
fn test_recv_fd_would_block_on_empty_socket_with_sender_open() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    // Nothing queued and the sender still open: EAGAIN, not EOF.
    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(e.current_context(), RecvFdError::WouldBlock) => {}
        _other => panic!("expected WouldBlock"),
    }
    drop(a);
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_closed_once_sender_drops() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    drop(a);
    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(e.current_context(), RecvFdError::Closed) => {}
        _other => panic!("expected Closed"),
    }
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_other_error_is_closed() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    // Closing the fd behind the wrapper makes recvmsg answer EBADF, not
    // EAGAIN: the non-EAGAIN error arm keeps answering `Closed`.
    // SAFETY: `b` is a valid open fd; it is closed once and never used raw again.
    let closed = unsafe { libc::close(b.as_raw()) };
    assert_eq!(closed, 0);
    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(e.current_context(), RecvFdError::Closed) => {}
        _other => panic!("expected Closed"),
    }
    drop(a);
    // `b` is already closed; LocalFd's drop closes it again (EBADF, ignored).
    drop(b);
    Ok(())
}

#[test]
fn test_recv_fd_queued_data_still_received_after_would_block() -> Result<(), SyscallError> {
    let (a, b) = socketpair()?;
    a.verify().expect("fd must have CLOEXEC");
    b.verify().expect("fd must have CLOEXEC");
    let mut buf = [0u8; TAG_MAX];
    match b.recv_fd(&mut buf, Pid::from_raw(0)) {
        Err(e) if matches!(e.current_context(), RecvFdError::WouldBlock) => {}
        _other => panic!("expected WouldBlock first"),
    }
    let (dummy_rd, dummy_wr) = pipe2(0)?;
    dummy_rd.verify().expect("fd must have CLOEXEC");
    dummy_wr.verify().expect("fd must have CLOEXEC");
    send_raw_msg(a.as_raw(), b"late\0", dummy_wr.as_raw())?;
    drop(dummy_wr);
    let (_fd, tag) = b
        .recv_fd(&mut buf, Pid::from_raw(0))
        .expect("queued data receives after WouldBlock");
    assert_eq!(tag.to_bytes(), b"late");
    drop(dummy_rd);
    drop(a);
    drop(b);
    Ok(())
}
