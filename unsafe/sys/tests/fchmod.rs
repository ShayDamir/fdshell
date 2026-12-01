#![allow(clippy::unwrap_used)]

use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use sys::ImportedFd;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop. pid + counter is
/// unique among *live* processes only, so the scratch must die with its
/// process: pids are recycled, and a dir that outlives its process is a later
/// run's inherited dir with that run's files in it (LESSONS, task #255; sweep
/// task #342). Removal is `.ok()`-tolerant: teardown never panics, and it runs
/// on a failing test's unwind, which is exactly the test that used to leak.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

fn scratch() -> Scratch {
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("fdshell-fchmod-{}-{}", std::process::id(), c));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

#[test]
fn fchmod_changes_mode() {
    let dir = scratch();
    let file = dir.join("f");
    std::fs::write(&file, b"x").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
    let cpath = std::ffi::CString::new(file.to_str().unwrap()).unwrap();

    // SAFETY: `cpath` is a valid NUL-terminated path; O_RDWR without O_CLOEXEC
    // yields an fd with CLOEXEC clear, satisfying the ImportedFd invariant.
    let raw = unsafe { libc::open(cpath.as_ptr(), libc::O_RDWR) };
    assert!(raw >= 0);
    // SAFETY: `raw` is a valid open fd with CLOEXEC clear (opened above).
    let fd = unsafe { ImportedFd::from_raw(raw) };
    fd.fchmod(0o640).unwrap();
    // SAFETY: `raw` is the valid open fd created above.
    unsafe { libc::close(raw) };

    // A stub returning Ok(()) without acting would leave the mode at 0o700.
    let st = sys::stat::stat(&cpath).unwrap();
    assert_eq!(st.mode & 0o777, 0o640);
}

#[test]
fn fstat_reports_owner_fields() {
    let dir = scratch();
    let file = dir.join("f");
    std::fs::write(&file, b"x").unwrap();
    // The `u+s` chmod is attempted, not assumed: the nix sandbox answers `EPERM`
    // for a special-bit chmod (measured 2026-12-01), so every assertion below
    // compares the crate's report with an oracle rather than with a mode this test
    // hoped to set.
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o4600)).ok();
    let cpath = std::ffi::CString::new(file.to_str().unwrap()).unwrap();

    // `libc::stat` is the oracle for the new `uid`/`gid`/`S_ISUID` surface: the
    // crate's `to_filestat` has to copy `st_uid`, `st_gid` and the whole mode
    // through for these to hold, and on a runner whose uid and gid differ
    // (measured: uid 1000 / gid 100) a swap of the two fields fails them.
    // SAFETY: zero-initialized `libc::stat` is valid (all integer fields) and
    // `cpath` is a valid NUL-terminated path.
    let mut raw: libc::stat = unsafe { core::mem::zeroed() };
    // SAFETY: `raw` is writable memory of the right type, `cpath` is a valid path.
    assert_eq!(unsafe { libc::stat(cpath.as_ptr(), &mut raw) }, 0);
    let st = sys::stat::stat(&cpath).unwrap();
    assert_eq!(st.uid, raw.st_uid);
    assert_eq!(st.gid, raw.st_gid);
    assert_eq!(st.mode, raw.st_mode);
    // The re-export names the same bit as `<sys/stat.h>`; the mode equality above
    // is what pins the copy.
    assert_eq!(sys::stat::S_ISUID, libc::S_ISUID);

    // SAFETY: `cpath` is a valid NUL-terminated path; O_RDWR without O_CLOEXEC
    // yields an fd with CLOEXEC clear, satisfying the ImportedFd invariant.
    let raw_fd = unsafe { libc::open(cpath.as_ptr(), libc::O_RDWR) };
    assert!(raw_fd >= 0);
    // SAFETY: `raw_fd` is a valid open fd with CLOEXEC clear (opened above).
    let fd = unsafe { ImportedFd::from_raw(raw_fd) };
    let via_fd = fd.fstat().unwrap();
    assert_eq!(via_fd.uid, st.uid);
    assert_eq!(via_fd.gid, st.gid);
    // SAFETY: `raw_fd` is the valid open fd created above.
    unsafe { libc::close(raw_fd) };
}

#[test]
fn fchmod_bad_fd_errors() {
    // SAFETY: -1 is never a valid fd; fchmod returns EBADF.
    let fd = unsafe { ImportedFd::from_raw(-1) };
    assert!(fd.fchmod(0o640).is_err());
}

#[test]
fn fstat_on_imported_fd_reports_the_real_mode() {
    let dir = scratch();
    let file = dir.join("f");
    std::fs::write(&file, b"x").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    let cpath = std::ffi::CString::new(file.to_str().unwrap()).unwrap();

    // SAFETY: `cpath` is a valid NUL-terminated path; O_RDWR without O_CLOEXEC
    // yields an fd with CLOEXEC clear, satisfying the ImportedFd invariant.
    let raw = unsafe { libc::open(cpath.as_ptr(), libc::O_RDWR) };
    assert!(raw >= 0);
    // SAFETY: `raw` is a valid open fd with CLOEXEC clear (opened above).
    let fd = unsafe { ImportedFd::from_raw(raw) };

    // The fd-side read of the same inode. `ImportedFd::fstat` had no caller
    // inside the `sys` package, so this is the only pin of it here; the mode is
    // the file's own, so an all-zero answer fails.
    assert_eq!(fd.fstat().unwrap().mode & 0o777, 0o640);
    // SAFETY: `raw` is the valid open fd created above.
    unsafe { libc::close(raw) };
}
