#![allow(clippy::unwrap_used)]

use testutil::scratch;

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

#[test]
fn mkdirat_creates_dir() {
    let dir = scratch("mkdirat");
    let dirfd = open_dir(&dir);
    sys::fileat::mkdirat(dirfd.at(), c"subdir", 0o755).unwrap();
    // A stub returning Ok(()) without acting would leave the dir absent.
    assert!(dir.join("subdir").is_dir());
}

#[test]
fn mkdirat_missing_parent_errors() {
    let dir = scratch("mkdirat");
    let dirfd = open_dir(&dir);
    assert!(sys::fileat::mkdirat(dirfd.at(), c"no/such/dir", 0o755).is_err());
}
