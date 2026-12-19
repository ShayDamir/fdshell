#![allow(clippy::unwrap_used)]

use sys::LocalFd;
use testutil::scratch;

// The regular-file tests exist to exercise on-disk paths, so each gets its own
// scratch dir: the shared guard allocates it exclusively (pid + counter, never
// inheriting a taken name) and its `Drop` removes it with the test (LESSONS:
// "pid + counter is collision-free only if").

/// Open `path` with `flags | O_CLOEXEC` and `mode`, returning a `LocalFd`.
///
/// `mode` is passed so `O_CREAT` files get readable permissions rather than
/// mode `0` (the varargs default when `libc::open` is called without it).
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

#[test]
fn copy_all_bytes() {
    let dir = scratch("cfra-all");
    let src = dir.join("src");
    std::fs::write(&src, b"hello world").unwrap();
    let dst = dir.join("dst");
    let in_fd = open(&src, libc::O_RDONLY, 0);
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);

    let copied = in_fd.copy_file_range_to(&out_fd, 11).unwrap();
    assert_eq!(copied, 11);
    assert_eq!(std::fs::read(&dst).unwrap(), b"hello world");
}

#[test]
fn copy_partial_bytes() {
    let dir = scratch("cfra-partial");
    let src = dir.join("src");
    std::fs::write(&src, b"hello world").unwrap();
    let dst = dir.join("dst");
    let in_fd = open(&src, libc::O_RDONLY, 0);
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);

    let copied = in_fd.copy_file_range_to(&out_fd, 5).unwrap();
    assert_eq!(copied, 5);
    assert_eq!(std::fs::read(&dst).unwrap(), b"hello");
}

#[test]
fn copy_zero_bytes() {
    let dir = scratch("cfra-zero");
    let src = dir.join("src");
    std::fs::write(&src, b"hello world").unwrap();
    let dst = dir.join("dst");
    let in_fd = open(&src, libc::O_RDONLY, 0);
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);

    let copied = in_fd.copy_file_range_to(&out_fd, 0).unwrap();
    assert_eq!(copied, 0);
    assert_eq!(std::fs::read(&dst).unwrap(), b"");
}

#[test]
fn copy_more_than_available_returns_available() {
    let dir = scratch("cfra-eof");
    let src = dir.join("src");
    std::fs::write(&src, b"hello world").unwrap();
    let dst = dir.join("dst");
    let in_fd = open(&src, libc::O_RDONLY, 0);
    let out_fd = open(&dst, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);

    // The kernel caps the copy to the bytes available at `in_fd`.
    let copied = in_fd.copy_file_range_to(&out_fd, 1000).unwrap();
    assert_eq!(copied, 11);
    assert_eq!(std::fs::read(&dst).unwrap(), b"hello world");
}

#[test]
fn copy_bad_fd_errors() {
    // SAFETY: -1 is never a valid fd; copy_file_range returns EBADF.
    let bad = unsafe { LocalFd::from_raw(-1) };
    assert!(bad.copy_file_range_to(&bad, 10).is_err());
}
