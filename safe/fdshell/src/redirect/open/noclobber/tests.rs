#![allow(clippy::unwrap_used)]

use alloc::borrow::ToOwned;

use super::classify;
use crate::error::redirect::OpenRedirectError;
use std::ffi::CString;
use sys::ShortCStr;
use testutil::{Scratch, scratch};

fn name(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

/// A regular file's fd is refused, naming the target — the classification
/// rides the opened fd, so a regular case is refused however the path was
/// reached (symlink included).
#[test]
fn a_regular_fd_is_refused() {
    let guard: Scratch = scratch("noclobber-classify");
    let path = guard.join("reg").to_str().unwrap().to_owned();
    std::fs::write(&path, b"keep").unwrap();
    let fd = sys::openat2::open(
        CString::new(path.clone()).unwrap().as_c_str(),
        sys::fcntl::O_WRONLY,
    )
    .unwrap();
    let report = classify(fd, name(&path)).err().unwrap();
    assert!(
        matches!(
            report.current_context(),
            OpenRedirectError::Noclobber { name } if name.eq_bytes(path.as_bytes())
        ),
        "the refusal names the target: {:?}",
        report.current_context()
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep");
}

/// A non-regular fd is kept: `/dev/null` is the measured row, and the
/// returned fd is the very one handed in.
#[test]
fn a_character_device_fd_is_kept() {
    let fd = sys::openat2::open(c"/dev/null", sys::fcntl::O_WRONLY).unwrap();
    let raw = fd.as_raw();
    let kept = classify(fd, name("/dev/null")).unwrap();
    assert_eq!(kept.as_raw(), raw, "the opened fd is kept, not re-opened");
    kept.verify().unwrap();
}
