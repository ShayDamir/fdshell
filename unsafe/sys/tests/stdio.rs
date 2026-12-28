use sys::SyscallError;
use sys::siginfo::WaitStatus;

/// Fork; the child closes `fd_to_close`, then `stdio::init()` must
/// fail (a closed stdio fd is a `GetFlags` error, not a silent pass).
/// The verdict travels back over a pipe (`b'E'` iff `init()` errs),
/// not the exit code alone: a panic in the forked child is caught by
/// the test harness and exits 0, so an exit-code-only check cannot
/// tell a killed `init()` from a panicked one.
fn init_fails_with_fd_closed(fd_to_close: i32) -> Result<(), SyscallError> {
    let mut fds = [0i32; 2];
    // SAFETY: `fds` is a valid two-slot array for `pipe`.
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let (ret, pidfd_opt) = sys::fork_pidfd::fork_pidfd()?;
    if ret.as_raw() == 0 {
        // SAFETY: the read end is unused in the child.
        unsafe { libc::close(fds[0]) };
        // SAFETY: closing one stdio fd in the forked child is safe;
        // the child exits immediately after.
        unsafe { libc::close(fd_to_close) };
        let byte = if sys::stdio::init().is_err() {
            b'E'
        } else {
            b'O'
        };
        // SAFETY: the write end is open in the child.
        unsafe { libc::write(fds[1], (&byte as *const u8).cast(), 1) };
        // SAFETY: the write end is open in the child.
        unsafe { libc::close(fds[1]) };
        sys::exit(0);
    }
    // SAFETY: the write end is unused in the parent.
    unsafe { libc::close(fds[1]) };
    let mut byte = [0u8; 1];
    // SAFETY: the read end is open in the parent.
    let n = unsafe { libc::read(fds[0], byte.as_mut_ptr().cast(), 1) };
    // SAFETY: the read end is open in the parent.
    unsafe { libc::close(fds[0]) };
    let pidfd = pidfd_opt.ok_or(sys::errno::EINVAL)?;
    match pidfd.wait_pidfd()? {
        WaitStatus::Exited(0) if n == 1 && byte[0] == b'E' => Ok(()),
        other => Err(match other {
            WaitStatus::Exited(code) => SyscallError::Other {
                errno: code,
                syscall: "wait_pidfd",
            },
            _ => SyscallError::Other {
                errno: sys::errno::EINVAL,
                syscall: "wait_pidfd",
            },
        }),
    }
}

#[test]
fn init_fails_when_any_stdio_fd_is_closed() -> Result<(), SyscallError> {
    init_fails_with_fd_closed(0)?;
    init_fails_with_fd_closed(1)?;
    init_fails_with_fd_closed(2)?;
    Ok(())
}

/// Set `FD_CLOEXEC` on 0/1/2 in the forked child, then run
/// `stdio::init()` and confirm the bit is clear and `verify()` passes
/// on all three statics. The parent only sees the child's exit code,
/// so the test process's own stdio is never touched.
#[test]
fn init_clears_cloexec_on_stdio() -> Result<(), SyscallError> {
    let (ret, pidfd_opt) = sys::fork_pidfd::fork_pidfd()?;
    if ret.as_raw() == 0 {
        for fd in [0, 1, 2] {
            // SAFETY: 0/1/2 are open in the forked child; F_SETFD only
            // toggles the close-on-exec flag.
            let r = unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
            if r == -1 {
                sys::exit(1);
            }
        }
        if sys::stdio::init().is_err() {
            sys::exit(2);
        }
        for fd in [0, 1, 2] {
            // SAFETY: 0/1/2 are open in the forked child; F_GETFD is
            // read-only.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags < 0 || flags & libc::FD_CLOEXEC != 0 {
                sys::exit(3);
            }
        }
        if sys::IN.verify().is_err() || sys::OUT.verify().is_err() || sys::ERR.verify().is_err() {
            sys::exit(4);
        }
        sys::exit(0);
    }
    let pidfd = pidfd_opt.ok_or(sys::errno::EINVAL)?;
    match pidfd.wait_pidfd()? {
        WaitStatus::Exited(0) => Ok(()),
        other => Err(match other {
            WaitStatus::Exited(n) => SyscallError::Other {
                errno: n,
                syscall: "wait_pidfd",
            },
            _ => SyscallError::Other {
                errno: sys::errno::EINVAL,
                syscall: "wait_pidfd",
            },
        }),
    }
}
