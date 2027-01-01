#![allow(clippy::unwrap_used)]

use sys::LocalFd;
use sys::pipe::pipe2;
use sys::splice::{SPLICE_F_MOVE, SPLICE_F_NONBLOCK};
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

/// Read everything available from `fd` into a fixed buffer.
fn read_upto(fd: &LocalFd, buf: &mut [u8]) -> usize {
    fd.read(buf).unwrap()
}

#[test]
fn splice_file_to_pipe() {
    let dir = scratch("splice-f2p");
    let src = dir.join("src");
    std::fs::write(&src, b"hello world").unwrap();
    let (rd, wr) = pipe2(0).unwrap();
    let in_fd = open(&src, libc::O_RDONLY, 0);

    let moved = in_fd.splice_to(&wr, 11, 0).unwrap();
    assert_eq!(moved, 11);

    let mut buf = [0u8; 32];
    assert_eq!(read_upto(&rd, &mut buf), 11);
    assert_eq!(&buf[..11], b"hello world");
}

#[test]
fn splice_pipe_to_file() {
    let dir = scratch("splice-p2f");
    let dst = dir.join("dst");
    let (rd, wr) = pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);

    let moved = rd.splice_to(&out_fd, 11, 0).unwrap();
    assert_eq!(moved, 11);
    assert_eq!(std::fs::read(&dst).unwrap(), b"hello world");
}

#[test]
fn splice_pipe_to_pipe() {
    let (rd1, wr1) = pipe2(0).unwrap();
    let (rd2, wr2) = pipe2(0).unwrap();
    wr1.write_all(b"hello world").unwrap();

    let moved = rd1.splice_to(&wr2, 11, SPLICE_F_MOVE).unwrap();
    assert_eq!(moved, 11);

    let mut buf = [0u8; 32];
    assert_eq!(read_upto(&rd2, &mut buf), 11);
    assert_eq!(&buf[..11], b"hello world");
}

#[test]
fn splice_partial_count() {
    let dir = scratch("splice-partial");
    let dst = dir.join("dst");
    let (rd, wr) = pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);

    let moved = rd.splice_to(&out_fd, 5, 0).unwrap();
    assert_eq!(moved, 5);
    assert_eq!(std::fs::read(&dst).unwrap(), b"hello");
}

#[test]
fn splice_request_beyond_available_returns_available() {
    // A short return is normal: the kernel caps at the bytes in the pipe.
    let (rd, wr) = pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    let (_rd2, wr2) = pipe2(0).unwrap();

    let moved = rd.splice_to(&wr2, 1000, 0).unwrap();
    assert_eq!(moved, 11);
}

#[test]
fn splice_nonblock_flag_accepted() {
    let (rd, wr) = pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    let (rd2, wr2) = pipe2(0).unwrap();

    let moved = rd.splice_to(&wr2, 11, SPLICE_F_NONBLOCK).unwrap();
    assert_eq!(moved, 11);
    let mut buf = [0u8; 32];
    assert_eq!(read_upto(&rd2, &mut buf), 11);
}

#[test]
fn splice_zero_count_moves_nothing() {
    let (rd, wr) = pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();

    assert_eq!(rd.splice_to(&wr, 0, 0).unwrap(), 0);
}

#[test]
fn splice_between_regular_files_errors() {
    let dir = scratch("splice-f2f");
    let src = dir.join("src");
    std::fs::write(&src, b"hello world").unwrap();
    let dst = dir.join("dst");
    let in_fd = open(&src, libc::O_RDONLY, 0);
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);

    // Neither end is a pipe: the kernel answers EINVAL.
    assert!(in_fd.splice_to(&out_fd, 11, 0).is_err());
}

#[test]
fn splice_bad_fd_errors() {
    // SAFETY: -1 is never a valid fd; splice returns EBADF.
    let bad = unsafe { LocalFd::from_raw(-1) };
    assert!(bad.splice_to(&bad, 10, 0).is_err());
}
