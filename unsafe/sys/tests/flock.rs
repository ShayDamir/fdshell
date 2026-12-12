#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::unwrap_used)]

use std::path::PathBuf;
use sys::fcntl::{LOCK_EX, LOCK_NB, LOCK_SH, LOCK_UN};
use sys::openat2::open;
use testutil::Scratch;

/// A scratch dir with a regular file `lock`; each test gets its own dir.
/// The returned pair is the lock path plus the dir's drop guard — bind both
/// (`let (path, _scratch) = …`), the guard names the test's scratch.
fn lock_file() -> (PathBuf, Scratch) {
    let guard = testutil::scratch("flock");
    std::fs::write(guard.join("lock"), b"").unwrap();
    (guard.0.join("lock"), guard)
}

fn open_lock(path: &std::path::Path) -> sys::LocalFd {
    let cpath = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    open(cpath.as_c_str(), libc::O_RDWR | libc::O_CLOEXEC).unwrap()
}

#[test]
fn exclusive_lock_succeeds_and_releases() {
    let (path, _scratch) = lock_file();
    let fd = open_lock(&path);
    fd.flock(LOCK_EX).unwrap();
    fd.flock(LOCK_UN).unwrap();
}

#[test]
fn second_exclusive_nowait_is_ewouldblock() {
    let (path, _scratch) = lock_file();
    let fd1 = open_lock(&path);
    fd1.flock(LOCK_EX).unwrap();
    let fd2 = open_lock(&path);
    let err = fd2.flock(LOCK_EX + LOCK_NB).unwrap_err();
    assert_eq!(err.errno(), libc::EWOULDBLOCK);
}

#[test]
fn shared_locks_do_not_conflict() {
    let (path, _scratch) = lock_file();
    let fd1 = open_lock(&path);
    fd1.flock(LOCK_SH).unwrap();
    let fd2 = open_lock(&path);
    fd2.flock(LOCK_SH + LOCK_NB).unwrap();
}

#[test]
fn shared_conflicts_with_exclusive_nowait() {
    let (path, _scratch) = lock_file();
    let fd1 = open_lock(&path);
    fd1.flock(LOCK_SH).unwrap();
    let fd2 = open_lock(&path);
    let err = fd2.flock(LOCK_EX + LOCK_NB).unwrap_err();
    assert_eq!(err.errno(), libc::EWOULDBLOCK);
}

#[test]
fn unlock_allows_exclusive_nowait() {
    let (path, _scratch) = lock_file();
    let fd1 = open_lock(&path);
    fd1.flock(LOCK_EX).unwrap();
    fd1.flock(LOCK_UN).unwrap();
    let fd2 = open_lock(&path);
    fd2.flock(LOCK_EX + LOCK_NB).unwrap();
}

#[test]
fn dup_of_locked_fd_does_not_conflict() {
    // A dup shares the open file description, so flock sees one lock holder.
    let (path, _scratch) = lock_file();
    let fd1 = open_lock(&path);
    fd1.flock(LOCK_EX).unwrap();
    let fd2 = sys::dup::dup_cloexec(fd1.as_raw()).unwrap();
    fd2.flock(LOCK_EX + LOCK_NB).unwrap();
}
