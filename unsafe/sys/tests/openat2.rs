#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use testutil::Scratch;

/// A test file inside a guarded per-test scratch dir: the returned pair is
/// the file path plus the dir's drop guard — bind both (`let (path, _scratch)
/// = …`). The old pid-named file in the temp-dir root leaked on the panic
/// path; the guard removes the whole dir when the test ends.
fn test_path() -> (PathBuf, Scratch) {
    let guard = testutil::scratch("openat2-test");
    (guard.join("file"), guard)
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

/// The non-create side of the mode decision: this kernel (7.3.8, measured by
/// task #723) answers `EINVAL` for a nonzero `mode` on an open without
/// `O_CREAT`, so the wrapper's `0` is load-bearing — the `&`→`|`/`^` mutants
/// at the decision (which hand every open `0o666`) fail this row (rules 2/4:
/// the bit is observed where it is observed, at the kernel's own validation).
#[test]
fn open_without_create_carries_no_mode() {
    sys::umask::init();
    let old = sys::umask::set(0o022);
    let (path, _scratch) = test_path();
    let cpath = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    let fd = sys::openat2::open(&cpath, sys::fcntl::O_WRONLY | sys::fcntl::O_CREAT).unwrap();
    drop(fd);
    let rd = sys::openat2::open(&cpath, sys::fcntl::O_RDONLY);
    assert!(
        rd.is_ok(),
        "a non-create open carries mode 0, got {:?}",
        rd.as_ref().err().map(|e| e.errno())
    );
    sys::umask::set(old);
}

/// A scratch dir with the resolve fixtures: `f`, `sub/g`, a relative symlink
/// `link_rel` → `f`, an absolute symlink `link_abs` → `f`, a directory
/// symlink `s_dir` → `sub`, a dangling `link_dangle`, and an escaping
/// relative symlink `esc_rel` → `..`.
fn resolve_dir() -> (PathBuf, Scratch) {
    let guard = testutil::scratch("openat2-test");
    std::fs::create_dir_all(guard.join("sub")).unwrap();
    std::fs::write(guard.join("f"), b"").unwrap();
    std::fs::write(guard.join("sub").join("g"), b"").unwrap();
    std::os::unix::fs::symlink("f", guard.join("link_rel")).unwrap();
    std::os::unix::fs::symlink(guard.join("f"), guard.join("link_abs")).unwrap();
    std::os::unix::fs::symlink("sub", guard.join("s_dir")).unwrap();
    std::os::unix::fs::symlink("nonexistent", guard.join("link_dangle")).unwrap();
    std::os::unix::fs::symlink("..", guard.join("esc_rel")).unwrap();
    (guard.0.clone(), guard)
}

/// One `openat2` probe against the dir's fd: `Ok(())` on success, the errno
/// otherwise. The dir fd is the probe's base, exactly like the shell's strict
/// opens.
fn probe(dir: &std::path::Path, name: &str, resolve: u64) -> Result<(), i32> {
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

/// `RESOLVE_BENEATH` rejects a resolution that leaves the starting directory —
/// `..`, an escaping symlink (`esc_rel` → `..`) and an absolute name — with
/// `EXDEV`, while names that stay inside (including `sub/..`, which returns to
/// the root) pass. `RESOLVE_IN_ROOT` has no errno of its own here (`..` → ok)
/// and `BENEATH|IN_ROOT` is `EINVAL` for every path, so neither is pinned
/// behaviourally; the parsed values (16, 32) carry them (task #735).
#[test]
fn resolve_beneath_rejects_an_escaping_resolution() {
    let (dir, _scratch) = resolve_dir();
    let beneath = sys::openat2::RESOLVE_BENEATH;
    assert!(probe(&dir, "f", beneath).is_ok());
    assert!(probe(&dir, "sub/g", beneath).is_ok());
    assert!(probe(&dir, "sub/..", beneath).is_ok());
    assert_eq!(probe(&dir, "..", beneath), Err(libc::EXDEV));
    assert_eq!(probe(&dir, "esc_rel", beneath), Err(libc::EXDEV));
    assert_eq!(probe(&dir, "/proc/self/cmdline", beneath), Err(libc::EXDEV));
}

/// `RESOLVE_NO_XDEV` rejects a path that *crosses a mount point* with `EXDEV`.
/// The crossing is measured against `/proc`: it is always a separate mount, so
/// the row needs no setup (`unshare -m` is refused for this uid, and `/dev` →
/// `/dev/shm` is the same fact but needs a write). The `resolve = 0` control on
/// the same name makes a missing `/proc` fail as a control mismatch, never as a
/// silent pass (task #735).
#[test]
fn resolve_no_xdev_rejects_a_mount_crossing() {
    let (dir, _scratch) = resolve_dir();
    assert!(probe(&dir, "/proc/self/cmdline", 0).is_ok());
    assert!(probe(&dir, "f", sys::openat2::RESOLVE_NO_XDEV).is_ok());
    assert_eq!(
        probe(&dir, "/proc/self/cmdline", sys::openat2::RESOLVE_NO_XDEV),
        Err(libc::EXDEV)
    );
}

/// `RESOLVE_NO_MAGICLINKS` rejects a procfs magiclink (`/proc/self/fd/N`) with
/// `ELOOP`, while the same name opens with `resolve = 0`. The control is what
/// makes a missing `/proc` fail loudly (task #735).
#[test]
fn resolve_no_magiclinks_rejects_a_proc_magiclink() {
    let (dir, _scratch) = resolve_dir();
    let keep = std::fs::File::open(&dir).unwrap();
    let magiclink = keep.as_raw_fd().to_string();
    let fd_dir = "/proc/self/fd";
    assert!(probe(std::path::Path::new(fd_dir), &magiclink, 0).is_ok());
    assert_eq!(
        probe(
            std::path::Path::new(fd_dir),
            &magiclink,
            sys::openat2::RESOLVE_NO_MAGICLINKS
        ),
        Err(libc::ELOOP)
    );
}
