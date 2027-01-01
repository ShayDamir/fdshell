#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;
use sys::LocalFd;
use sys::fcntl::O_DIRECTORY;
use sys::siginfo::WaitStatus;

use super::{CompanionHandle, Launch, State};
use crate::completion::Provider;

fn fdshell_bin() -> sys::ShortCStr {
    let exe = std::env::current_exe().unwrap();
    let bin = exe
        .parent()
        .and_then(|parent| parent.parent())
        .unwrap()
        .join("fdshell");
    assert!(
        bin.exists(),
        "fdshell bin not built next to the test binary: {}",
        bin.display()
    );
    sys::ShortCStr::from_vec(bin.into_os_string().into_encoded_bytes()).unwrap()
}

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

fn touch(guard: &testutil::Scratch, name: &str) {
    std::fs::write(guard.join(name), b"").unwrap();
}

fn sorted(mut found: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    found.sort_unstable();
    found
}

fn pidfd_raw(launch: &Launch) -> i32 {
    match &launch.state {
        State::Running { pidfd, .. } => pidfd.as_raw(),
        State::Shutdown { pidfd } => pidfd.as_raw(),
        _ => panic!("no pidfd in state"),
    }
}

fn ask(client: &super::super::Companion, word: &[u8]) -> Vec<Vec<u8>> {
    client.candidates(b"", 0, word)
}

#[test]
fn round_trip_and_started_once() {
    let guard = testutil::scratch("companion-once");
    for name in ["alpha", "alpine", "beta"] {
        touch(&guard, name);
    }
    let dirfd = pinned(&guard);
    let mut launch = Launch::new();
    let first = launch.ensure(Some(&fdshell_bin()), Some(&dirfd));
    let client = first.unwrap();
    assert_eq!(
        sorted(ask(client, b"al")),
        alloc::vec![b"alpha ".to_vec(), b"alpine ".to_vec()]
    );
    let pid = pidfd_raw(&launch);
    let again = launch.ensure(Some(&fdshell_bin()), Some(&dirfd));
    assert!(again.is_some());
    assert_eq!(pidfd_raw(&launch), pid, "second use reuses the companion");
    match &launch.state {
        State::Running { pidfd, .. } => assert_eq!(pidfd.poll_exit().unwrap(), None),
        _ => panic!("companion still running"),
    }
    launch.shutdown();
}

#[test]
fn closing_the_client_exits_on_eof_without_a_zombie() {
    let guard = testutil::scratch("companion-eof");
    touch(&guard, "alpha");
    let dirfd = pinned(&guard);
    let mut launch = Launch::new();
    assert!(launch.ensure(Some(&fdshell_bin()), Some(&dirfd)).is_some());
    let State::Running { client, pidfd } = core::mem::replace(&mut launch.state, State::Failed)
    else {
        panic!("running");
    };
    drop(client);
    // Blocking wait: the companion must have noticed EOF on its own,
    // not a signal — its exit status is the proof.
    assert_eq!(pidfd.wait_stop_or_exit().unwrap(), WaitStatus::Exited(0));
    assert!(pidfd.poll_exit().is_err(), "reaped once: no zombie");
}

#[test]
fn launch_failure_is_terminal() {
    let guard = testutil::scratch("companion-failure");
    let dirfd = pinned(&guard);
    let mut launch = Launch::new();
    let bad: sys::ShortCStr = c"/nonexistent/fdshell-companion".into();
    assert!(launch.ensure(Some(&bad), Some(&dirfd)).is_none());
    assert!(matches!(launch.state, State::Failed));
    // No retry storm: even a valid command afterwards is refused.
    assert!(launch.ensure(Some(&fdshell_bin()), Some(&dirfd)).is_none());
}

#[test]
fn no_command_or_empty_does_not_latch() {
    let guard = testutil::scratch("companion-unset");
    touch(&guard, "alpha");
    let dirfd = pinned(&guard);
    let mut launch = Launch::new();
    assert!(launch.ensure(None, Some(&dirfd)).is_none());
    assert!(matches!(launch.state, State::Untried));
    assert!(
        launch
            .ensure(Some(&sys::ShortCStr::new()), Some(&dirfd))
            .is_none()
    );
    assert!(matches!(launch.state, State::Untried));
    let client = launch.ensure(Some(&fdshell_bin()), Some(&dirfd)).unwrap();
    assert_eq!(ask(client, b"a"), alloc::vec![b"alpha ".to_vec()]);
    launch.shutdown();
}

#[test]
fn command_without_dirfd_is_terminal() {
    let mut launch = Launch::new();
    assert!(launch.ensure(Some(&fdshell_bin()), None).is_none());
    assert!(matches!(launch.state, State::Failed));
}

fn running_with(blocking: bool) -> (Launch, LocalFd) {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let (pid, pidfd) = sys::fork_pidfd::fork_pidfd().unwrap();
    if pid.as_raw() == 0 {
        if blocking {
            let mut byte = [0u8; 1];
            let _ = rd.read(&mut byte);
        }
        sys::exit(0);
    }
    drop(rd);
    let (shell, peer) = sys::net::socketpair().unwrap();
    let client = super::super::Companion::new(shell).unwrap();
    drop(peer);
    let launch = Launch {
        state: State::Running {
            client,
            pidfd: pidfd.unwrap(),
        },
    };
    (launch, wr)
}

#[test]
fn shutdown_signals_and_reaps_a_still_running_child() {
    let (mut launch, _keep_write_end) = running_with(true);
    launch.shutdown();
    match &launch.state {
        State::Shutdown { pidfd } => assert!(pidfd.poll_exit().is_err()),
        _ => panic!("shutdown keeps the pidfd"),
    }
}

#[test]
fn shutdown_after_exit_is_quiet_and_idempotent() {
    let (mut launch, _keep_write_end) = running_with(false);
    launch.shutdown();
    launch.shutdown();
    assert!(matches!(launch.state, State::Shutdown { .. }));
}

#[test]
fn shutdown_when_already_reaped_is_quiet() {
    let (mut launch, _keep_write_end) = running_with(false);
    match &launch.state {
        State::Running { pidfd, .. } => {
            assert_eq!(pidfd.wait_stop_or_exit().unwrap(), WaitStatus::Exited(0));
        }
        _ => panic!("running"),
    }
    launch.shutdown();
    assert!(matches!(launch.state, State::Shutdown { .. }));
}

#[test]
fn handle_shutdown_on_untried_is_a_noop() {
    let handle = CompanionHandle::new();
    handle.shutdown();
    assert!(matches!(handle.launch().state, State::Untried));
}
