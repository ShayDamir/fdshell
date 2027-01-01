// mutants: --include-test shellfd
use crate::LocalFd;
use core::ffi::CStr;
use core::sync::atomic::{AtomicBool, Ordering};

pub const TAG_MAX: usize = 4096;

/// The `FDSHELL_PROTOCOL` value advertised beside `FDSHELL_SOCKET`: version
/// 1 is a NUL-terminated tag plus exactly one file descriptor; version 2
/// adds the tag-only `ready` frame (`docs/manual/protocol.md`).
pub const PROTOCOL_VERSION: u32 = 2;

/// The tag of the tag-only readiness frame: data `ready\0`, no control
/// message and no file descriptor.
pub const READY_TAG: &CStr = c"ready";

/// A frame received on a shellfd socket: an fd frame, or the tag-only
/// `ready` frame. `TagOnly` is produced only for `READY_TAG`; every
/// other no-fd frame is still `RecvFdError::NoFd`.
pub enum Received<'a> {
    Fd(LocalFd, &'a CStr),
    TagOnly(&'a CStr),
}

static CAPTURE_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_capture_active(active: bool) {
    CAPTURE_ACTIVE.store(active, Ordering::Release);
}

pub fn capture_active() -> bool {
    CAPTURE_ACTIVE.load(Ordering::Acquire)
}

#[repr(C)]
struct CmsgBuf {
    hdr: libc::cmsghdr,
    fd: libc::c_int,
}

mod iovec;

mod send_fd;

mod recv_fd;

mod recv_msg;

/// Failure to receive a tagged file descriptor over a socket.
#[derive(Debug, displaydoc::Display)]
pub enum RecvFdError {
    /// sender disconnected (zero-length read)
    Closed,
    /// no data yet: the socket is non-blocking and a sender may still send
    WouldBlock,
    /// control data truncated by kernel (MSG_CTRUNC)
    CtrlTruncated,
    /// impossible
    // Truly never: `recv_msg.rs`'s cmsg guard needs a short SCM_CREDENTIALS payload,
    // and the kernel rejects a truncated one at send time
    // (tests/shellfd.rs::test_recv_fd_truncated_creds); its close() arm is §4.4's
    // propagation of a kernel-delivered fd's error, and no such fd fails close
    // (tests/shellfd.rs::test_recv_fd_keeps_first_closes_rest).
    // Chore #516: excluded from later respawns.
    Never,
    /// no SCM_RIGHTS fd in message
    NoFd,
    /// sender pid mismatch (got {0}, expected {1})
    PidMismatch(i32, i32),
    /// tag not null-terminated
    TagNotNul,
    /// tag exceeds buffer capacity
    TagTooLong,
}

impl core::error::Error for RecvFdError {}
