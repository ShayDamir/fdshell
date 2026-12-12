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
fn symlinkat_creates_link() {
    let dir = scratch("symlinkat");
    std::fs::write(dir.join("target"), b"content").unwrap();
    let link = dir.join("link");

    let target = std::ffi::CString::new("target").unwrap();
    let newpath = std::ffi::CString::new("link").unwrap();
    let dirfd = open_dir(&dir);
    sys::fileat::symlinkat(&target, dirfd.at(), &newpath).unwrap();

    // A stub returning Ok(()) without acting would leave no link behind.
    assert_eq!(
        std::fs::read_link(&link).unwrap(),
        std::path::Path::new("target")
    );
}

#[test]
fn symlinkat_eexist() {
    let dir = scratch("symlinkat");
    let dirfd = open_dir(&dir);
    let target = std::ffi::CString::new("t").unwrap();
    let newpath = std::ffi::CString::new("link").unwrap();
    sys::fileat::symlinkat(&target, dirfd.at(), &newpath).unwrap();

    let err = sys::fileat::symlinkat(&target, dirfd.at(), &newpath).unwrap_err();
    assert_eq!(err, sys::SyscallError::EEXIST("unknown"));
}

#[test]
fn symlinkat_missing_parent_is_enoent() {
    let dir = scratch("symlinkat");
    let dirfd = open_dir(&dir);
    // `nope/link`: the parent `nope` does not exist.
    let target = std::ffi::CString::new("t").unwrap();
    let newpath = std::ffi::CString::new("nope/link").unwrap();
    let err = sys::fileat::symlinkat(&target, dirfd.at(), &newpath).unwrap_err();
    assert_eq!(err, sys::SyscallError::ENOENT("unknown"));
}

#[test]
fn symlinkat_nondirectory_dirfd_is_enotdir() {
    let dir = scratch("symlinkat");
    let file = dir.join("f");
    std::fs::write(&file, b"x").unwrap();
    let cfile = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
    let fd = sys::openat2::open(cfile.as_c_str(), sys::fcntl::O_RDWR).unwrap();

    let target = std::ffi::CString::new("t").unwrap();
    let newpath = std::ffi::CString::new("link").unwrap();
    let err = sys::fileat::symlinkat(&target, fd.at(), &newpath).unwrap_err();
    assert_eq!(
        err,
        sys::SyscallError::Other {
            errno: libc::ENOTDIR,
            syscall: "unknown"
        }
    );
    drop(fd);
}
