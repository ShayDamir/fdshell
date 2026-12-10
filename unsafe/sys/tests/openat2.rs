#![allow(clippy::unwrap_used)]

use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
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

/// A test file inside a guarded per-test scratch dir: the returned pair is
/// the file path plus the dir's drop guard — bind both (`let (path, _scratch)
/// = …`). The old pid-named file in the temp-dir root leaked on the panic
/// path; the guard removes the whole dir when the test ends.
fn test_path() -> (PathBuf, Scratch) {
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("fdshell-openat2-test-{}-{}", std::process::id(), c));
    std::fs::create_dir_all(&dir).unwrap();
    (dir.join("file"), Scratch(dir))
}

#[test]
fn open_with_create_writes() {
    let (path, _scratch) = test_path();
    let cpath = std::ffi::CString::new(path.to_str().unwrap()).unwrap();

    let fd = sys::openat2::open(&cpath, sys::fcntl::O_WRONLY | sys::fcntl::O_CREAT).unwrap();
    drop(fd);
    assert!(path.exists(), "file should have been created");
}

/// The `open()` wrapper's implicit create mode: `0o666` masked by the umask,
/// decided by the flags' `O_CREAT` bit. Both rows pin the arithmetic of that
/// decision (task #229): a create with `O_CREAT` **alone** must still carry
/// the mode (the `&`→`^` mutant computes `O_CREAT ^ O_CREAT == 0` and drops
/// it), and a create with any other bits must not lose it (the `!=`→`==`
/// mutant inverts the test). The umask is set to a known value so the expected
/// mode is exact.
#[test]
fn open_create_carries_the_umask_masked_mode() {
    sys::umask::init();
    let old = sys::umask::set(0o022);
    for flags in [
        sys::fcntl::O_CREAT,
        sys::fcntl::O_WRONLY | sys::fcntl::O_CREAT,
    ] {
        let (path, _scratch) = test_path();
        let cpath = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        let fd = sys::openat2::open(&cpath, flags).unwrap();
        drop(fd);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(
            mode & 0o7777,
            0o666 & !0o022,
            "flags {flags:o}: created mode"
        );
    }
    sys::umask::set(old);
}

/// A scratch dir with the resolve fixtures: `f`, `sub/g`, a relative symlink
/// `link_rel` → `f`, an absolute symlink `link_abs` → `f`, a directory
/// symlink `s_dir` → `sub`, and a dangling `link_dangle`.
fn resolve_dir() -> (PathBuf, Scratch) {
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("fdshell-openat2-test-{}-{}", std::process::id(), c));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("f"), b"").unwrap();
    std::fs::write(dir.join("sub").join("g"), b"").unwrap();
    std::os::unix::fs::symlink("f", dir.join("link_rel")).unwrap();
    std::os::unix::fs::symlink(dir.join("f"), dir.join("link_abs")).unwrap();
    std::os::unix::fs::symlink("sub", dir.join("s_dir")).unwrap();
    std::os::unix::fs::symlink("nonexistent", dir.join("link_dangle")).unwrap();
    (dir.clone(), Scratch(dir))
}

/// One `openat2` probe against the dir's fd: `Ok(())` on success, the errno
/// otherwise. The dir fd is the probe's base, exactly like the shell's strict
/// opens.
fn probe(dir: &std::path::Path, name: &str, resolve: u64) -> Result<(), i32> {
    use std::os::unix::io::AsRawFd;
    let dfd = std::fs::File::open(dir).unwrap();
    // SAFETY: `dfd` outlives the probe call; `from_raw` takes the live fd.
    let at = unsafe { sys::AtFd::from_raw(dfd.as_raw_fd()) };
    let name = std::ffi::CString::new(name).unwrap();
    let how = sys::openat2::OpenHow {
        flags: sys::fcntl::O_RDONLY as u64,
        mode: 0,
        resolve,
    };
    match sys::openat2::openat2(at, name.as_c_str(), &how) {
        Ok(fd) => {
            drop(fd);
            Ok(())
        }
        Err(e) => Err(e.errno()),
    }
}

/// The `RESOLVE_*` constants are the uapi bit values verbatim — they are
/// **not** in name order: `NO_XDEV` is bit 0, `NO_SYMLINKS` is bit 2 (task
/// #229: a copy from memory swapped the two, and the builtins' pins asserted
/// parsed values only, so nothing caught it). The names the builtins'
/// `--resolve` and the shell's strict opens pass to the kernel are these.
#[test]
fn resolve_constants_are_the_uapi_values() {
    assert_eq!(sys::openat2::RESOLVE_NO_XDEV, 1);
    assert_eq!(sys::openat2::RESOLVE_NO_MAGICLINKS, 2);
    assert_eq!(sys::openat2::RESOLVE_NO_SYMLINKS, 4);
    assert_eq!(sys::openat2::RESOLVE_BENEATH, 8);
    assert_eq!(sys::openat2::RESOLVE_IN_ROOT, 16);
    assert_eq!(sys::openat2::RESOLVE_CACHED, 32);
    assert_ne!(
        sys::openat2::RESOLVE_NO_SYMLINKS,
        sys::openat2::RESOLVE_NO_XDEV
    );
}

/// `RESOLVE_NO_SYMLINKS` rejects a symlink component — final or middle — with
/// `ELOOP`, and leaves plain names and `..` alone (the CWD semantics strict
/// mode keeps). Measured rows, task #229; the pin makes a re-swap of the
/// constants fail here, at the surface that uses them.
#[test]
fn resolve_no_symlinks_rejects_symlink_components() {
    let (dir, _scratch) = resolve_dir();
    let no_symlinks = sys::openat2::RESOLVE_NO_SYMLINKS;
    assert!(probe(&dir, "f", no_symlinks).is_ok());
    assert!(probe(&dir, "sub", no_symlinks).is_ok());
    assert!(probe(&dir, "sub/g", no_symlinks).is_ok());
    assert!(probe(&dir, "..", no_symlinks).is_ok());
    assert!(probe(&dir, "sub/..", no_symlinks).is_ok());
    assert!(probe(&dir, "./f", no_symlinks).is_ok());
    assert_eq!(probe(&dir, "link_rel", no_symlinks), Err(libc::ELOOP));
    assert_eq!(probe(&dir, "link_abs", no_symlinks), Err(libc::ELOOP));
    assert_eq!(probe(&dir, "link_dangle", no_symlinks), Err(libc::ELOOP));
    assert_eq!(probe(&dir, "s_dir", no_symlinks), Err(libc::ELOOP));
    assert_eq!(probe(&dir, "s_dir/g", no_symlinks), Err(libc::ELOOP));
}

/// `RESOLVE_NO_XDEV` rejects an absolute symlink target with `EXDEV` — the
/// resolution jumps out of the starting mount — while a relative symlink and
/// plain names pass. Distinct from `NO_SYMLINKS` (which rejects the same
/// relative symlink too): the two constants must not be swapped (task #229).
#[test]
fn resolve_no_xdev_rejects_absolute_symlink_targets() {
    let (dir, _scratch) = resolve_dir();
    let no_xdev = sys::openat2::RESOLVE_NO_XDEV;
    assert!(probe(&dir, "f", no_xdev).is_ok());
    assert!(probe(&dir, "sub/g", no_xdev).is_ok());
    assert!(probe(&dir, "..", no_xdev).is_ok());
    assert!(probe(&dir, "link_rel", no_xdev).is_ok());
    assert_eq!(probe(&dir, "link_abs", no_xdev), Err(libc::EXDEV));
}
