#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;

use sys::fcntl::O_DIRECTORY;

use super::executable;

#[test]
fn a_nul_name_is_not_executable() {
    // A directory entry name cannot contain a NUL byte, so this guards
    // the defensive `from_slice` failure in `executable`; call it
    // directly to cover that branch.
    let guard = testutil::scratch("cmd-path-nul-name");
    let dir =
        sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap();
    assert!(!executable(&dir, b"bad\0name"));
}
