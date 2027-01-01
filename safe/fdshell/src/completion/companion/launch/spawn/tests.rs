#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;

use sys::LocalFd;
use sys::fcntl::O_DIRECTORY;

use super::{prepare_child_fds, prepare_program};

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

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

#[test]
fn prepare_program_opens_the_command_and_the_hand_off() {
    let guard = testutil::scratch("spawn-good");
    let dirfd = pinned(&guard);
    let (_shell, child_end) = sys::net::socketpair().unwrap();
    let program = prepare_program(&fdshell_bin(), child_end, &dirfd).unwrap();
    assert_eq!(program.argv.len(), 1);
    assert_eq!(
        program.argv.first().unwrap().to_bytes(),
        b"fdshell-companion"
    );
    assert_eq!(program.envp.len(), 2);
}

#[test]
fn prepare_program_rejects_a_missing_command() {
    let guard = testutil::scratch("spawn-missing");
    let dirfd = pinned(&guard);
    let (_shell, child_end) = sys::net::socketpair().unwrap();
    let bad: sys::ShortCStr = c"/nonexistent/fdshell-companion".into();
    assert!(prepare_program(&bad, child_end, &dirfd).is_err());
}

#[test]
fn prepare_child_fds_renders_both_numbers() {
    let guard = testutil::scratch("companion-prepare");
    let dirfd = pinned(&guard);
    let (_shell, child_end) = sys::net::socketpair().unwrap();
    let (argv, envp) = prepare_child_fds(child_end, &dirfd).unwrap();
    assert_eq!(argv.len(), 1);
    assert_eq!(argv.first().unwrap().to_bytes(), b"fdshell-companion");
    let entries: Vec<&str> = envp
        .iter()
        .map(|entry| entry.as_ref().to_str().unwrap())
        .collect();
    let sock: i32 = entries
        .iter()
        .find(|entry| entry.starts_with("FDSHELL_COMPANION_SOCK="))
        .unwrap()
        .strip_prefix("FDSHELL_COMPANION_SOCK=")
        .unwrap()
        .parse()
        .unwrap();
    let dir: i32 = entries
        .iter()
        .find(|entry| entry.starts_with("FDSHELL_COMPANION_DIRFD="))
        .unwrap()
        .strip_prefix("FDSHELL_COMPANION_DIRFD=")
        .unwrap()
        .parse()
        .unwrap();
    assert!(sock >= 0 && dir >= 0 && sock != dir);
}
