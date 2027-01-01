#![allow(clippy::unwrap_used)]

use sys::LocalFd;
use testutil::scratch;

/// Open `path` with `flags | O_CLOEXEC` and `mode`, returning a `LocalFd`.
fn open(path: &std::path::Path, flags: i32, mode: u32) -> LocalFd {
    let cpath = std::ffi::CString::new(path.as_os_str().to_str().unwrap()).unwrap();
    // SAFETY: `cpath` is a valid NUL-terminated CStr built from a path with no
    // interior NUL; `libc::open` only reads the path plus the scalar flags and
    // mode and returns an fd number, dereferencing no pointer.
    let raw = unsafe { libc::open(cpath.as_ptr(), flags | libc::O_CLOEXEC, mode) };
    assert!(raw >= 0);
    // SAFETY: `raw` is a valid open fd just created above.
    unsafe { LocalFd::from_raw(raw) }
}

fn source(dir: &std::path::Path, name: &str, bytes: &[u8]) -> LocalFd {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    open(&path, libc::O_RDONLY, 0)
}

#[test]
fn sendfile_file_to_socket() {
    let dir = scratch("sendfile-f2s");
    let in_fd = source(&dir, "src", b"hello world");
    let (sock, peer) = sys::net::socketpair().unwrap();

    let sent = in_fd.sendfile_to(&sock, 11).unwrap();
    assert_eq!(sent, 11);

    let mut buf = [0u8; 32];
    assert_eq!(peer.read(&mut buf).unwrap(), 11);
    assert_eq!(&buf[..11], b"hello world");
}

#[test]
fn sendfile_partial_count() {
    let dir = scratch("sendfile-partial");
    let in_fd = source(&dir, "src", b"hello world");
    let (sock, peer) = sys::net::socketpair().unwrap();

    let sent = in_fd.sendfile_to(&sock, 5).unwrap();
    assert_eq!(sent, 5);

    let mut buf = [0u8; 32];
    assert_eq!(peer.read(&mut buf).unwrap(), 5);
    assert_eq!(&buf[..5], b"hello");
}

#[test]
fn sendfile_request_beyond_available_returns_available() {
    // The kernel caps the send at the bytes left in the input file.
    let dir = scratch("sendfile-eof");
    let in_fd = source(&dir, "src", b"hello world");
    let (sock, _peer) = sys::net::socketpair().unwrap();

    assert_eq!(in_fd.sendfile_to(&sock, 1000).unwrap(), 11);
}

#[test]
fn sendfile_zero_count_sends_nothing() {
    let dir = scratch("sendfile-zero");
    let in_fd = source(&dir, "src", b"hello world");
    let (sock, _peer) = sys::net::socketpair().unwrap();

    assert_eq!(in_fd.sendfile_to(&sock, 0).unwrap(), 0);
}

#[test]
fn sendfile_to_regular_file_copies() {
    // Unlike the man page's socket-only description, this kernel's
    // `sendfile` accepts a regular-file destination (and advances both
    // offsets), degenerating to a plain copy — pinned so a future kernel
    // change is a test failure, not a silent behaviour change.
    let dir = scratch("sendfile-f2f");
    let in_fd = source(&dir, "src", b"hello world");
    let dst = dir.join("dst");
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);

    assert_eq!(in_fd.sendfile_to(&out_fd, 11).unwrap(), 11);
    assert_eq!(std::fs::read(&dst).unwrap(), b"hello world");
}

#[test]
fn sendfile_to_pipe_copies() {
    // A pipe destination is likewise accepted by this kernel.
    let dir = scratch("sendfile-f2p");
    let in_fd = source(&dir, "src", b"hello world");
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();

    assert_eq!(in_fd.sendfile_to(&wr, 11).unwrap(), 11);
    let mut buf = [0u8; 32];
    assert_eq!(rd.read(&mut buf).unwrap(), 11);
    assert_eq!(&buf[..11], b"hello world");
}

#[test]
fn sendfile_from_socket_errors() {
    // Pins the `(out, in)` argument order: with the ends swapped, the
    // socket-as-input call would send from a non-regular file.
    let dir = scratch("sendfile-s2f");
    let dst = dir.join("dst");
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);
    let (sock, _peer) = sys::net::socketpair().unwrap();

    assert!(sock.sendfile_to(&out_fd, 11).is_err());
}

#[test]
fn sendfile_bad_fd_errors() {
    // SAFETY: -1 is never a valid fd; sendfile returns EBADF.
    let bad = unsafe { LocalFd::from_raw(-1) };
    assert!(bad.sendfile_to(&bad, 10).is_err());
}
