#![allow(clippy::unwrap_used)]

use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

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
    let dir = std::env::temp_dir().join(format!("fdshell-utimensat-{}-{}", std::process::id(), c));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

fn open_dir(path: &std::path::Path) -> sys::LocalFd {
    let cdir = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    // SAFETY: `cdir` is a valid NUL-terminated path; O_RDONLY|O_DIRECTORY|O_CLOEXEC
    // yields a valid dirfd with CLOEXEC set, satisfying the LocalFd invariant.
    let raw = unsafe {
        libc::open(
            cdir.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    assert!(raw >= 0);
    // SAFETY: `raw` is a valid open dirfd with CLOEXEC set.
    unsafe { sys::LocalFd::from_raw(raw) }
}

/// mtime in epoch seconds, following symlinks (stat).
fn mtime_secs(path: &std::path::Path) -> i64 {
    let st = std::fs::metadata(path).unwrap().modified().unwrap();
    st.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// atime in epoch seconds, following symlinks (stat).
fn atime_secs(path: &std::path::Path) -> i64 {
    let st = std::fs::metadata(path).unwrap().accessed().unwrap();
    st.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// mtime in epoch seconds of the link itself, read through `sys::stat::lstat`
/// — the crate's own lstat surface, so a stubbed `lstat` is caught here.
fn lmtime_secs(path: &std::path::Path) -> i64 {
    let cpath = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    sys::stat::lstat(&cpath).unwrap().mtime
}

/// Stat calls do not bump atime (relatime), so these helpers are safe to mix.
fn epoch(sec: i64) -> sys::fileat::Timespec {
    sys::fileat::Timespec {
        tv_sec: sec,
        tv_nsec: 0,
    }
}

const NOW: sys::fileat::Timespec = sys::fileat::Timespec {
    tv_sec: 0,
    tv_nsec: sys::fileat::UTIME_NOW,
};
const OMIT: sys::fileat::Timespec = sys::fileat::Timespec {
    tv_sec: 0,
    tv_nsec: sys::fileat::UTIME_OMIT,
};

#[test]
fn utimensat_sets_epoch() {
    let dir = scratch();
    std::fs::write(dir.join("f"), b"x").unwrap();
    let dirfd = open_dir(&dir);
    let path = std::ffi::CString::new("f").unwrap();
    sys::fileat::utimensat(dirfd.at(), &path, &epoch(1234567890), &epoch(1234567890), 0).unwrap();
    assert_eq!(mtime_secs(&dir.join("f")), 1234567890);
}

/// Both halves of **both** timestamps survive the round trip through
/// `sys::stat`: `mtime_nsec` and `atime_nsec` are populated, not just the second
/// halves — the shell orders `-nt`/`-ot` on mtime against mtime and `-N` on
/// mtime against atime, and bash compares nanoseconds. The atime and mtime are
/// set to *distinct* values, so a field swap in `to_filestat` fails here.
#[test]
fn stat_reports_both_halves_of_the_mtime() {
    let dir = scratch();
    std::fs::write(dir.join("f"), b"x").unwrap();
    let dirfd = open_dir(&dir);
    let path = std::ffi::CString::new("f").unwrap();
    let atime = sys::fileat::Timespec {
        tv_sec: 100,
        tv_nsec: 100_000_000,
    };
    let mtime = sys::fileat::Timespec {
        tv_sec: 100,
        tv_nsec: 900_000_000,
    };
    sys::fileat::utimensat(dirfd.at(), &path, &atime, &mtime, 0).unwrap();
    let cpath = std::ffi::CString::new(dir.join("f").to_str().unwrap()).unwrap();
    let st = sys::stat::stat(&cpath).unwrap();
    assert_eq!((st.mtime, st.mtime_nsec), (100, 900_000_000));
    assert_eq!((st.atime, st.atime_nsec), (100, 100_000_000));
    let lst = sys::stat::lstat(&cpath).unwrap();
    assert_eq!((lst.mtime, lst.mtime_nsec), (100, 900_000_000));
    assert_eq!((lst.atime, lst.atime_nsec), (100, 100_000_000));
}

#[test]
fn utimensat_now_is_current() {
    let dir = scratch();
    std::fs::write(dir.join("f"), b"x").unwrap();
    let dirfd = open_dir(&dir);
    let path = std::ffi::CString::new("f").unwrap();
    sys::fileat::utimensat(dirfd.at(), &path, &NOW, &NOW, 0).unwrap();
    let m = mtime_secs(&dir.join("f"));
    let real = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!(
        (m - real).abs() <= 5,
        "mtime {m} not within 5s of now {real}"
    );
}

#[test]
fn utimensat_omit_leaves_mtime() {
    let dir = scratch();
    std::fs::write(dir.join("f"), b"x").unwrap();
    let dirfd = open_dir(&dir);
    let path = std::ffi::CString::new("f").unwrap();
    sys::fileat::utimensat(dirfd.at(), &path, &epoch(1111111111), &epoch(1111111111), 0).unwrap();
    assert_eq!(mtime_secs(&dir.join("f")), 1111111111);
    assert_eq!(atime_secs(&dir.join("f")), 1111111111);
    // atime -> now, mtime -> omit: mtime stays, atime moves.
    sys::fileat::utimensat(dirfd.at(), &path, &NOW, &OMIT, 0).unwrap();
    assert_eq!(
        mtime_secs(&dir.join("f")),
        1111111111,
        "mtime must be untouched by UTIME_OMIT"
    );
    assert_ne!(
        atime_secs(&dir.join("f")),
        1111111111,
        "atime must move to now"
    );
}

#[test]
fn utimensat_nofollow_updates_link_not_target() {
    let dir = scratch();
    let target = dir.join("target");
    std::fs::write(&target, b"x").unwrap();
    let link = dir.join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let dirfd = open_dir(&dir);
    // Pin the target's mtime to a distinct value so the two can be told apart.
    let tpath = std::ffi::CString::new("target").unwrap();
    sys::fileat::utimensat(
        dirfd.at(),
        &tpath,
        &epoch(2222222222),
        &epoch(2222222222),
        0,
    )
    .unwrap();
    // Update the link's own timestamps, not the target's.
    let lpath = std::ffi::CString::new("link").unwrap();
    sys::fileat::utimensat(
        dirfd.at(),
        &lpath,
        &epoch(1234567890),
        &epoch(1234567890),
        sys::fileat::AT_SYMLINK_NOFOLLOW,
    )
    .unwrap();
    assert_eq!(lmtime_secs(&link), 1234567890, "link mtime must be set");
    assert_eq!(
        mtime_secs(&target),
        2222222222,
        "target mtime must be untouched"
    );
}

#[test]
fn utimensat_enoent() {
    let dir = scratch();
    let dirfd = open_dir(&dir);
    let path = std::ffi::CString::new("nope").unwrap();
    let err = sys::fileat::utimensat(dirfd.at(), &path, &NOW, &NOW, 0).unwrap_err();
    assert_eq!(err, sys::SyscallError::ENOENT("unknown"));
}

#[test]
fn utimensat_nondirectory_dirfd_is_enotdir() {
    let dir = scratch();
    let file = dir.join("f");
    std::fs::write(&file, b"x").unwrap();
    let cfile = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
    let fd = sys::openat2::open(cfile.as_c_str(), sys::fcntl::O_RDWR).unwrap();
    let path = std::ffi::CString::new("f").unwrap();
    let err = sys::fileat::utimensat(fd.at(), &path, &NOW, &NOW, 0).unwrap_err();
    assert_eq!(
        err,
        sys::SyscallError::Other {
            errno: libc::ENOTDIR,
            syscall: "unknown"
        }
    );
    drop(fd);
}
