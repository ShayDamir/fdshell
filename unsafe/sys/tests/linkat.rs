#![allow(clippy::unwrap_used)]

use std::os::unix::fs::MetadataExt;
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

/// Opens an unlinked `O_TMPFILE` in `dir` with the given mode.
fn open_tmpfile(dir: &sys::LocalFd, mode: u64) -> sys::LocalFd {
    sys::openat2::openat2(
        dir.at(),
        c".",
        &sys::openat2::OpenHow::new((sys::fcntl::O_RDWR | sys::fcntl::O_TMPFILE) as u64, mode),
    )
    .unwrap()
}

#[test]
fn linkat_publishes_tmpfile() {
    let dir = scratch("linkat");
    let dirfd = open_dir(&dir);
    let tmp = open_tmpfile(&dirfd, 0o600);
    tmp.write_all(b"hello").unwrap();
    // Before publishing, the directory must not list the target.
    assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 0);

    sys::fileat::linkat(tmp.at(), c"", dirfd.at(), c"out", sys::fcntl::AT_EMPTY_PATH).unwrap();

    assert_eq!(std::fs::read(dir.join("out")).unwrap(), b"hello");
    assert_eq!(
        std::fs::metadata(dir.join("out")).unwrap().mode() & 0o777,
        0o600
    );
}

#[test]
fn linkat_republish_is_eexist() {
    let dir = scratch("linkat");
    let dirfd = open_dir(&dir);
    let tmp = open_tmpfile(&dirfd, 0o644);
    sys::fileat::linkat(tmp.at(), c"", dirfd.at(), c"out", sys::fcntl::AT_EMPTY_PATH).unwrap();
    let err = sys::fileat::linkat(tmp.at(), c"", dirfd.at(), c"out", sys::fcntl::AT_EMPTY_PATH)
        .unwrap_err();
    assert_eq!(err, sys::SyscallError::EEXIST("unknown"));
}

#[test]
fn tmpfile_with_o_creat_is_einval() {
    let dir = scratch("linkat");
    let dirfd = open_dir(&dir);
    let err = match sys::openat2::openat2(
        dirfd.at(),
        c".",
        &sys::openat2::OpenHow::new(
            (sys::fcntl::O_RDWR | sys::fcntl::O_TMPFILE | sys::fcntl::O_CREAT) as u64,
            0o600,
        ),
    ) {
        Ok(_) => panic!("O_TMPFILE|O_CREAT must fail"),
        Err(e) => e,
    };
    assert_eq!(err, sys::SyscallError::EINVAL("unknown"));
}

#[test]
fn linkat_named_hard_link() {
    let dir = scratch("linkat");
    std::fs::write(dir.join("a"), b"shared").unwrap();
    let dirfd = open_dir(&dir);
    sys::fileat::linkat(dirfd.at(), c"a", dirfd.at(), c"b", 0).unwrap();
    assert_eq!(std::fs::read(dir.join("b")).unwrap(), b"shared");
    assert_eq!(
        std::fs::metadata(dir.join("a")).unwrap().ino(),
        std::fs::metadata(dir.join("b")).unwrap().ino()
    );
}

#[test]
fn linkat_missing_new_parent_is_enoent() {
    let dir = scratch("linkat");
    let dirfd = open_dir(&dir);
    let err = sys::fileat::linkat(dirfd.at(), c"a", dirfd.at(), c"nope/b", 0).unwrap_err();
    assert_eq!(err, sys::SyscallError::ENOENT("unknown"));
}

#[test]
fn linkat_nondirectory_newdirfd_is_enotdir() {
    let dir = scratch("linkat");
    let file = dir.join("f");
    std::fs::write(&file, b"x").unwrap();
    let cfile = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
    let fd = sys::openat2::open(cfile.as_c_str(), sys::fcntl::O_RDWR).unwrap();
    let err = sys::fileat::linkat(fd.at(), c"f", fd.at(), c"b", 0).unwrap_err();
    assert_eq!(
        err,
        sys::SyscallError::Other {
            errno: libc::ENOTDIR,
            syscall: "unknown"
        }
    );
    drop(fd);
}

#[test]
fn linkat_tmpfile_nonempty_oldpath_without_empty_path_is_enotdir() {
    // Without `AT_EMPTY_PATH` the kernel resolves `oldpath` against the
    // `olddirfd`, and an `O_TMPFILE` fd is not a directory.
    let dir = scratch("linkat");
    let dirfd = open_dir(&dir);
    let tmp = open_tmpfile(&dirfd, 0o644);
    let err = sys::fileat::linkat(tmp.at(), c"x", dirfd.at(), c"out", 0).unwrap_err();
    assert_eq!(
        err,
        sys::SyscallError::Other {
            errno: libc::ENOTDIR,
            syscall: "unknown"
        }
    );
}
