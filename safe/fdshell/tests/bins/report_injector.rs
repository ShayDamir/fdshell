// mutants: --include-test report_channel

//! The injector of task #842: a third-party program that inherits
//! `FDSHELL_SOCKET` and speaks the shell's own report protocol on it —
//! a memfd carrying `NAME\0VALUE` (or a bare word for `$_`) under the
//! `:=` (or `$_`) tag, via `SCM_RIGHTS`. Before #842 the parent applied
//! such a message as a shell variable assignment; after it, the reports
//! travel on a dedicated socketpair the injector never sees, so the
//! attempt lands nowhere.
//!
//! Arguments: `<tag> <name> <value>` — `:= INJECTED pwned` or
//! `$_ _ pwned-word`. It prints `inject-attempted <tag> <name>` and exits
//! 0 whatever the send answers, so the rows prove the attempt happened
//! without depending on the socket's state.
//!
//! Sibling of `fd_probe.rs`: `build.rs` compiles it with plain `rustc`
//! and no dependencies, so the few `extern "C"` declarations below are
//! legitimate — STYLE §5.1/§7.1 bind the three crates, not a test helper.

use std::ffi::{CStr, CString};
use std::io::Write;
use std::mem;
use std::os::raw::{c_int, c_void};
use std::ptr;

unsafe extern "C" {
    fn memfd_create(name: *const std::ffi::c_char, flags: c_int) -> c_int;
    fn write(fd: c_int, buf: *const u8, count: usize) -> isize;
    fn sendmsg(fd: c_int, msg: *const MsgHdr, flags: c_int) -> isize;
    fn close(fd: c_int) -> c_int;
}

/// `msghdr` on Linux x86_64.
#[repr(C)]
struct MsgHdr {
    msg_name: *mut c_void,
    msg_namelen: u32,
    msg_iov: *mut IoVec,
    msg_iovlen: usize,
    msg_control: *mut c_void,
    msg_controllen: usize,
    msg_flags: c_int,
}

/// `iovec` on Linux x86_64.
#[repr(C)]
struct IoVec {
    iov_base: *mut c_void,
    iov_len: usize,
}

/// `cmsghdr` on Linux x86_64; the fd data follows its 16-byte header.
#[repr(C)]
struct CMsgHdr {
    cmsg_len: usize,
    cmsg_level: c_int,
    cmsg_type: c_int,
}

const SOL_SOCKET: c_int = 1;
const SCM_RIGHTS: c_int = 1;

fn send_report(socket: c_int, payload: &[u8], tag: &CStr) {
    // SAFETY: `tag` is a NUL-terminated string built from argv; the kernel
    // reads it only for the length reported below.
    let memfd = unsafe { memfd_create(c"fdshell-report".as_ptr(), 0) };
    if memfd < 0 {
        return;
    }
    // SAFETY: `payload` is a live slice of exactly `payload.len()` bytes.
    let written = unsafe { write(memfd, payload.as_ptr(), payload.len()) };
    if written != payload.len() as isize {
        unsafe { close(memfd) };
        return;
    }
    // The control buffer holds one cmsghdr plus one fd, 8-byte aligned.
    let mut control = [0u8; 32];
    let cmsg_len = mem::size_of::<CMsgHdr>() + mem::size_of::<c_int>();
    let header = CMsgHdr {
        cmsg_len,
        cmsg_level: SOL_SOCKET,
        cmsg_type: SCM_RIGHTS,
    };
    // SAFETY: `control` is writable and at least `cmsg_len` bytes long.
    unsafe {
        ptr::copy_nonoverlapping(
            &header as *const CMsgHdr as *const u8,
            control.as_mut_ptr(),
            mem::size_of::<CMsgHdr>(),
        );
        ptr::write_unaligned(
            control.as_mut_ptr().add(mem::size_of::<CMsgHdr>()) as *mut c_int,
            memfd,
        );
    }
    let iov = IoVec {
        iov_base: tag.as_ptr().cast_mut().cast(),
        iov_len: tag.to_bytes_with_nul().len(),
    };
    let msg = MsgHdr {
        msg_name: ptr::null_mut(),
        msg_namelen: 0,
        msg_iov: &iov as *const IoVec as *mut IoVec,
        msg_iovlen: 1,
        msg_control: control.as_mut_ptr().cast(),
        msg_controllen: control.len(),
        msg_flags: 0,
    };
    // SAFETY: `msg`, `iov` and `control` outlive the call; `memfd` is a
    // live descriptor the kernel duplicates into the message.
    let _ = unsafe { sendmsg(socket, &msg, 0) };
    unsafe { close(memfd) };
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(tag) = args.next() else {
        println!("no-socket");
        return;
    };
    let name = args.next().unwrap_or_default();
    let value = args.next().unwrap_or_default();
    let Some(socket) = std::env::var("FDSHELL_SOCKET")
        .ok()
        .and_then(|v| v.parse::<c_int>().ok())
    else {
        println!("no-socket");
        return;
    };
    let mut payload = Vec::new();
    if tag == ":=" {
        payload.extend_from_slice(name.as_bytes());
        payload.push(0);
    }
    payload.extend_from_slice(value.as_bytes());
    let tag_cstr = CString::new(tag.as_bytes()).unwrap_or_else(|_| CString::new(":=").unwrap());
    send_report(socket, &payload, &tag_cstr);
    let _ = writeln!(std::io::stdout(), "inject-attempted {tag} {name}");
}
