#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;
use sys::LocalFd;
use sys::fcntl::O_DIRECTORY;

use super::LazyCompanion;
use crate::completion::Provider;
use crate::completion::companion::CompanionHandle;

fn fdshell_bin() -> sys::ShortCStr {
    let exe = std::env::current_exe().unwrap();
    let bin = exe
        .parent()
        .and_then(|parent| parent.parent())
        .unwrap()
        .join("fdshell");
    assert!(bin.exists(), "fdshell bin not built: {}", bin.display());
    sys::ShortCStr::from_vec(bin.into_os_string().into_encoded_bytes()).unwrap()
}

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

#[test]
fn unset_command_answers_nothing_and_launches_later() {
    let guard = testutil::scratch("lazy-unset");
    std::fs::write(guard.join("alpha"), b"").unwrap();
    let dirfd = pinned(&guard);
    let handle = alloc::rc::Rc::new(CompanionHandle::new());
    let provider = LazyCompanion::new(handle.clone(), None, Some(dirfd));
    assert_eq!(provider.candidates(b"", 0, b"a"), Vec::<Vec<u8>>::new());
    let provider = LazyCompanion::new(handle, Some(fdshell_bin()), Some(pinned(&guard)));
    assert_eq!(
        provider.candidates(b"", 0, b"a"),
        alloc::vec![b"alpha ".to_vec()]
    );
}

#[test]
fn failed_launch_answers_nothing_and_never_retries() {
    let guard = testutil::scratch("lazy-failed");
    let dirfd = pinned(&guard);
    let handle = alloc::rc::Rc::new(CompanionHandle::new());
    let bad: sys::ShortCStr = c"/nonexistent/fdshell-companion".into();
    let provider = LazyCompanion::new(handle, Some(bad), Some(dirfd));
    assert_eq!(provider.candidates(b"", 0, b"a"), Vec::<Vec<u8>>::new());
    assert_eq!(provider.candidates(b"", 0, b"a"), Vec::<Vec<u8>>::new());
}
