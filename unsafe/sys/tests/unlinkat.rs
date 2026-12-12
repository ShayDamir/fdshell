#![allow(clippy::unwrap_used)]

use testutil::scratch;

#[test]
fn unlinkat_file() {
    let dir = scratch("unlinkat-test");
    let file = dir.join("testfile");
    std::fs::write(&file, b"hello").unwrap();
    assert!(file.exists());

    let path = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
    sys::fileat::unlinkat(sys::AtFd::cwd(), &path, 0).unwrap();
    assert!(!file.exists());
}

#[test]
fn unlinkat_dir() {
    let dir = scratch("unlinkat-test");
    let sub = dir.join("subdir");
    std::fs::create_dir_all(&sub).unwrap();
    assert!(sub.exists());

    let path = std::ffi::CString::new(sub.to_str().unwrap()).unwrap();
    sys::fileat::unlinkat(sys::AtFd::cwd(), &path, sys::fileat::AT_REMOVEDIR).unwrap();
    assert!(!sub.exists());
}

#[test]
fn unlinkat_enoent() {
    let dir = scratch("unlinkat-test");
    let missing = dir.join("does-not-exist");
    let path = std::ffi::CString::new(missing.to_str().unwrap()).unwrap();
    let err = sys::fileat::unlinkat(sys::AtFd::cwd(), &path, 0).unwrap_err();
    assert_eq!(err, sys::SyscallError::ENOENT("unknown"));
}

#[test]
fn unlinkat_notdir() {
    let dir = scratch("unlinkat-test");
    let file = dir.join("afile");
    std::fs::write(&file, b"x").unwrap();
    // AT_REMOVEDIR on a regular file should fail with ENOTDIR
    let path = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
    let err =
        sys::fileat::unlinkat(sys::AtFd::cwd(), &path, sys::fileat::AT_REMOVEDIR).unwrap_err();
    assert_eq!(
        err,
        sys::SyscallError::Other {
            errno: libc::ENOTDIR,
            syscall: "unknown"
        }
    );
}
