#![allow(clippy::unwrap_used)]

use super::{
    handle_eventfd, handle_fchmod, handle_linkat, handle_symlinkat, handle_timerfd,
    handle_unlinkat, handle_utimensat,
};
use crate::child::Ctx;
use crate::state::ShellState;
use alloc::string::ToString;
use core::ffi::CStr;
use std::ffi::CString;
use std::path::PathBuf;
use testutil::{Scratch, scratch};

/// A regular file inside a guarded per-test dir: the fd, its path, and the
/// dir's drop guard — bind all three.
fn temp_file() -> (sys::LocalFd, PathBuf, Scratch) {
    let dir = scratch("fchmod-test");
    let path = dir.join("f");
    let path_c = CString::new(path.to_str().unwrap()).unwrap();
    let fd = sys::openat2::open(
        path_c.as_c_str(),
        sys::fcntl::O_CREAT | sys::fcntl::O_WRONLY,
    )
    .unwrap();
    (fd, path, dir)
}

#[test]
fn fchmod_success_returns_zero() {
    let (local, _path, _scratch) = temp_file();
    let exported = local.export().unwrap();
    let fd_c = CString::new(exported.as_raw().to_string()).unwrap();
    let refs: [&CStr; 2] = [c"644", fd_c.as_c_str()];
    let result = handle_fchmod(&mut Ctx::new(
        c"fchmod".into(),
        &refs,
        &[],
        &mut ShellState::new(),
    ));
    assert_eq!(result.unwrap(), 0);
    drop(local);
}

#[test]
fn fchmod_no_args_is_error() {
    let result = handle_fchmod(&mut Ctx::new(
        c"fchmod".into(),
        &[],
        &[],
        &mut ShellState::new(),
    ));
    assert!(result.is_err());
}

#[test]
fn unlinkat_success_returns_zero() {
    let (local, path, _scratch) = temp_file();
    let path_c = CString::new(path.to_str().unwrap()).unwrap();
    let refs: [&CStr; 1] = [path_c.as_c_str()];
    let result = handle_unlinkat(&mut Ctx::new(
        c"unlinkat".into(),
        &refs,
        &[],
        &mut ShellState::new(),
    ));
    assert_eq!(result.unwrap(), 0);
    drop(local);
    assert!(!path.exists());
}

#[test]
fn unlinkat_no_args_is_error() {
    let result = handle_unlinkat(&mut Ctx::new(
        c"unlinkat".into(),
        &[],
        &[],
        &mut ShellState::new(),
    ));
    assert!(result.is_err());
}

#[test]
fn symlinkat_success_returns_zero() {
    let _scratch = scratch("symlinkat-handler");
    let link = _scratch.join("link");
    let link_c = CString::new(link.to_str().unwrap()).unwrap();
    let refs: [&CStr; 2] = [c"target", link_c.as_c_str()];
    let result = handle_symlinkat(&mut Ctx::new(
        c"symlinkat".into(),
        &refs,
        &[],
        &mut ShellState::new(),
    ));
    assert_eq!(result.unwrap(), 0);
    assert!(
        std::fs::symlink_metadata(&link).is_ok(),
        "link should exist"
    );
}

#[test]
fn symlinkat_no_args_is_error() {
    let result = handle_symlinkat(&mut Ctx::new(
        c"symlinkat".into(),
        &[],
        &[],
        &mut ShellState::new(),
    ));
    assert!(result.is_err());
}

#[test]
fn utimensat_success_returns_zero() {
    let (local, path, _scratch) = temp_file();
    let path_c = CString::new(path.to_str().unwrap()).unwrap();
    let refs: [&CStr; 3] = [c"--mtime", c"1234567890", path_c.as_c_str()];
    let result = handle_utimensat(&mut Ctx::new(
        c"utimensat".into(),
        &refs,
        &[],
        &mut ShellState::new(),
    ));
    assert_eq!(result.unwrap(), 0);
    drop(local);
}

#[test]
fn utimensat_no_args_is_error() {
    let result = handle_utimensat(&mut Ctx::new(
        c"utimensat".into(),
        &[],
        &[],
        &mut ShellState::new(),
    ));
    assert!(result.is_err());
}

#[test]
fn linkat_success_returns_zero() {
    let dir = scratch("linkat-handler");
    let a = dir.join("a");
    let b = dir.join("b");
    std::fs::write(&a, "hello").unwrap();
    let a_c = CString::new(a.to_str().unwrap()).unwrap();
    let b_c = CString::new(b.to_str().unwrap()).unwrap();
    let refs: [&CStr; 2] = [a_c.as_c_str(), b_c.as_c_str()];
    let result = handle_linkat(&mut Ctx::new(
        c"linkat".into(),
        &refs,
        &[],
        &mut ShellState::new(),
    ));
    assert_eq!(result.unwrap(), 0);
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "hello");
}

#[test]
fn linkat_no_args_is_error() {
    let result = handle_linkat(&mut Ctx::new(
        c"linkat".into(),
        &[],
        &[],
        &mut ShellState::new(),
    ));
    assert!(result.is_err());
}

#[test]
fn timerfd_no_args_is_error() {
    let result = handle_timerfd(&mut Ctx::new(
        c"timerfd".into(),
        &[],
        &[],
        &mut ShellState::new(),
    ));
    assert!(result.is_err());
}

#[test]
fn eventfd_no_args_is_error() {
    let result = handle_eventfd(&mut Ctx::new(
        c"eventfd".into(),
        &[],
        &[],
        &mut ShellState::new(),
    ));
    assert!(result.is_err());
}

#[test]
fn timerfd_success_sends_fd() {
    let (shell_sock, receiver) = sys::net::socketpair().unwrap();
    shell_sock.verify().unwrap();
    receiver.verify().unwrap();
    sys::shellfd::set_capture_active(true);

    let mut state = ShellState::new();
    state.set_shell_sock(shell_sock);

    // A one-shot timer armed ~10ms out.
    let refs: [&CStr; 2] = [c"0", c"10000000"];
    let result = handle_timerfd(&mut Ctx::new(c"timerfd".into(), &refs, &[], &mut state));
    assert_eq!(result.unwrap(), 0);

    let mut buf = [0u8; sys::shellfd::TAG_MAX];
    let pid = sys::Pid::from_raw(std::process::id() as i32);
    let (fd, tag) = receiver.recv_fd(&mut buf, pid).unwrap();
    fd.verify().unwrap();
    assert_eq!(tag.to_bytes(), b"timerfd");

    // The one-shot timer fires after ~10ms, making the fd readable.
    let mut pfd = [sys::poll::PollFd::new(fd.as_raw(), sys::poll::POLLIN)];
    let n = sys::poll::poll(&mut pfd, 2000).unwrap();
    assert_eq!(n, 1);
    let revents = pfd.first().unwrap().revents;
    assert_ne!(revents & sys::poll::POLLIN, 0);
}

#[test]
fn eventfd_success_sends_fd() {
    let (shell_sock, receiver) = sys::net::socketpair().unwrap();
    shell_sock.verify().unwrap();
    receiver.verify().unwrap();
    sys::shellfd::set_capture_active(true);

    let mut state = ShellState::new();
    state.set_shell_sock(shell_sock);

    let refs: [&CStr; 1] = [c"1"];
    let result = handle_eventfd(&mut Ctx::new(c"eventfd".into(), &refs, &[], &mut state));
    assert_eq!(result.unwrap(), 0);

    let mut buf = [0u8; sys::shellfd::TAG_MAX];
    let pid = sys::Pid::from_raw(std::process::id() as i32);
    let (fd, tag) = receiver.recv_fd(&mut buf, pid).unwrap();
    fd.verify().unwrap();
    assert_eq!(tag.to_bytes(), b"eventfd");

    // The non-zero initial counter makes the fd readable.
    let mut pfd = [sys::poll::PollFd::new(fd.as_raw(), sys::poll::POLLIN)];
    let n = sys::poll::poll(&mut pfd, 2000).unwrap();
    assert_eq!(n, 1);
    let revents = pfd.first().unwrap().revents;
    assert_ne!(revents & sys::poll::POLLIN, 0);
}
