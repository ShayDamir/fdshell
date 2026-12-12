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
fn renameat2_renames_file() {
    let dir = scratch("renameat2");
    std::fs::write(dir.join("a"), b"x").unwrap();
    let dirfd = open_dir(&dir);
    sys::fileat::renameat2(dirfd.at(), c"a", dirfd.at(), c"b", 0).unwrap();
    // A stub returning Ok(()) without acting would leave "a" and drop "b".
    assert!(!dir.join("a").exists());
    assert!(dir.join("b").exists());
}

#[test]
fn renameat2_missing_source_errors() {
    let dir = scratch("renameat2");
    let dirfd = open_dir(&dir);
    assert!(sys::fileat::renameat2(dirfd.at(), c"nope", dirfd.at(), c"b", 0).is_err());
}
