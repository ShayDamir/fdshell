#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;

use core::ffi::CStr;
use error_stack::Report;
use sys::ShortCStr;

use crate::error::BuiltinError;

use super::parse::{SendfileConfig, sendfile_parse};

/// Build the substituted `refs` (command line, checked for `--help`) and the
/// expanded `args` (the `%var` tokens, so `%` is intact), then parse.
fn parse(args: &[&str]) -> Result<SendfileConfig, Report<BuiltinError>> {
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&CStr> = cs.iter().map(|s| s.as_c_str()).collect();
    let origs: Vec<ShortCStr> = args
        .iter()
        .map(|a| ShortCStr::from_vec(a.as_bytes().to_vec()).unwrap())
        .collect();
    sendfile_parse(&refs, &origs)
}

fn is(e: &Report<BuiltinError>, what: &'static str) -> bool {
    matches!(
        e.current_context(),
        BuiltinError::InvalidArgument(s) if *s == what
    )
}

#[test]
fn parses_two_fd_vars() {
    let cfg = parse(&["%in", "%out"]).unwrap();
    assert_eq!(cfg.in_var.as_bytes().unwrap(), b"in");
    assert_eq!(cfg.out_var.as_bytes().unwrap(), b"out");
    assert_eq!(cfg.count, None);
}

#[test]
fn parses_optional_count() {
    let cfg = parse(&["%in", "%out", "100"]).unwrap();
    assert_eq!(cfg.count, Some(100));
}

#[test]
fn parses_zero_count() {
    let cfg = parse(&["%in", "%out", "0"]).unwrap();
    assert_eq!(cfg.count, Some(0));
}

#[test]
fn help_on_help_flag() {
    for args in [&["%in", "%out", "--help"][..], &["%in", "%out", "-h"][..]] {
        assert!(matches!(
            parse(args).unwrap_err().current_context(),
            BuiltinError::Help
        ));
    }
}

#[test]
fn requires_in_var() {
    assert!(matches!(
        parse(&[]).unwrap_err().current_context(),
        BuiltinError::MissingArgument("in fd var")
    ));
}

#[test]
fn requires_out_var() {
    assert!(matches!(
        parse(&["%in"]).unwrap_err().current_context(),
        BuiltinError::MissingArgument("out fd var")
    ));
}

#[test]
fn in_var_must_have_percent() {
    assert!(is(&parse(&["in", "%out"]).unwrap_err(), "in fd var"));
}

#[test]
fn in_var_must_not_be_empty() {
    assert!(is(&parse(&["%", "%out"]).unwrap_err(), "in fd var"));
}

#[test]
fn in_var_must_not_embed_percent() {
    assert!(is(&parse(&["%a%b", "%out"]).unwrap_err(), "in fd var"));
}

#[test]
fn out_var_must_have_percent() {
    assert!(is(&parse(&["%in", "out"]).unwrap_err(), "out fd var"));
}

#[test]
fn extra_positional_is_invalid_arg() {
    assert!(is(
        &parse(&["%in", "%out", "100", "extra"]).unwrap_err(),
        "arg"
    ));
}

#[test]
fn count_must_be_numeric() {
    assert!(is(&parse(&["%in", "%out", "abc"]).unwrap_err(), "count"));
}

#[test]
fn count_must_not_be_negative() {
    assert!(is(&parse(&["%in", "%out", "-5"]).unwrap_err(), "count"));
}

#[test]
fn count_must_not_overflow() {
    assert!(is(
        &parse(&["%in", "%out", "99999999999999999999911"]).unwrap_err(),
        "count"
    ));
}

// ---------------------------------------------------------------------------
// Exec path (`sendfile_exec`): real files via openat2, sockets via
// `sys::net::socketpair` (non-blocking, so small sends never block).
// ---------------------------------------------------------------------------

use std::path::Path;

use sys::fcntl::{O_CREAT, O_NONBLOCK, O_RDONLY, O_TRUNC, O_WRONLY};
use testutil::Scratch;

use super::sendfile_exec;
use sys::LocalFd;

fn scratch() -> Scratch {
    testutil::scratch("sendfile")
}

fn cfg(count: Option<u64>) -> SendfileConfig {
    SendfileConfig {
        in_var: ShortCStr::from_vec(b"%in".to_vec()).unwrap(),
        out_var: ShortCStr::from_vec(b"%out".to_vec()).unwrap(),
        count,
    }
}

fn open(path: &Path, flags: i32) -> LocalFd {
    let p = CString::new(path.to_str().unwrap().as_bytes()).unwrap();
    sys::openat2::open(p.as_c_str(), flags).unwrap()
}

fn source(path: &Path, bytes: &[u8]) -> LocalFd {
    let w = open(path, O_WRONLY | O_CREAT | O_TRUNC);
    w.write_all(bytes).unwrap();
    drop(w);
    open(path, O_RDONLY)
}

fn dest(path: &Path) -> LocalFd {
    open(path, O_WRONLY | O_CREAT | O_TRUNC)
}

fn contents(path: &Path) -> Vec<u8> {
    let fd = open(path, O_RDONLY);
    let mut buf = Vec::new();
    loop {
        let mut chunk = [0u8; 256];
        match fd.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend(chunk.iter().take(n).copied()),
            Err(_) => break,
        }
    }
    buf
}

fn read_peer(fd: &LocalFd) -> Vec<u8> {
    let mut buf = Vec::new();
    loop {
        let mut chunk = [0u8; 256];
        match fd.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend(chunk.iter().take(n).copied()),
            Err(_) => break,
        }
    }
    buf
}

#[test]
fn sends_file_to_socket_with_count() {
    let scratch = scratch();
    let in_fd = source(&scratch.join("src"), b"hello world");
    let (sock, peer) = sys::net::socketpair().unwrap();
    let n = sendfile_exec(&cfg(Some(11)), &in_fd, &sock).unwrap();
    assert_eq!(n, 11);
    assert_eq!(read_peer(&peer), b"hello world");
}

#[test]
fn sends_file_to_socket_to_eof() {
    let scratch = scratch();
    let in_fd = source(&scratch.join("src"), b"hello world");
    let (sock, peer) = sys::net::socketpair().unwrap();
    let n = sendfile_exec(&cfg(None), &in_fd, &sock).unwrap();
    assert_eq!(n, 11);
    assert_eq!(read_peer(&peer), b"hello world");
}

#[test]
fn explicit_count_smaller_than_available() {
    let scratch = scratch();
    let in_fd = source(&scratch.join("src"), b"hello world");
    let (sock, peer) = sys::net::socketpair().unwrap();
    let n = sendfile_exec(&cfg(Some(5)), &in_fd, &sock).unwrap();
    assert_eq!(n, 5);
    assert_eq!(read_peer(&peer), b"hello");
}

#[test]
fn explicit_zero_count_sends_nothing() {
    let scratch = scratch();
    let in_fd = source(&scratch.join("src"), b"hello world");
    let (sock, _peer) = sys::net::socketpair().unwrap();
    assert_eq!(sendfile_exec(&cfg(Some(0)), &in_fd, &sock).unwrap(), 0);
}

#[test]
fn count_beyond_available_is_up_to_not_error() {
    let scratch = scratch();
    let in_fd = source(&scratch.join("src"), b"hello world");
    let (sock, peer) = sys::net::socketpair().unwrap();
    let n = sendfile_exec(&cfg(Some(100)), &in_fd, &sock).unwrap();
    assert_eq!(n, 11);
    assert_eq!(read_peer(&peer), b"hello world");
}

#[test]
fn regular_file_destination_copies_on_this_kernel() {
    // This kernel's `sendfile` accepts a regular-file destination (see
    // the lesson in docs/lessons/linux-syscalls-and-uapi.md), so the
    // builtin copies rather than erroring.
    let scratch = scratch();
    let in_fd = source(&scratch.join("src"), b"hello world");
    let out_fd = dest(&scratch.join("dst"));
    let n = sendfile_exec(&cfg(Some(11)), &in_fd, &out_fd).unwrap();
    assert_eq!(n, 11);
    assert_eq!(contents(&scratch.join("dst")), b"hello world");
}

#[test]
fn nonblock_pipe_destination_reports_sent_so_far() {
    // An `O_NONBLOCK` pipe destination answers `EAGAIN` once it would
    // block: the bytes already sent are reported, not lost to a
    // syscall error with nothing printed. (The kernel may stop after
    // a short return, so assert the invariant, not a fill amount.)
    let scratch = scratch();
    let payload: Vec<u8> = (0..70_000u32)
        .map(|i| b'a' + u8::try_from(i % 26).unwrap())
        .collect();
    let in_fd = source(&scratch.join("src"), &payload);
    let (rd, wr) = sys::pipe::pipe2(O_NONBLOCK).unwrap();
    let n = sendfile_exec(&cfg(Some(200_000)), &in_fd, &wr).unwrap();
    assert!(n > 0 && n < 200_000, "n={n}");
    drop(wr);
    assert_eq!(read_peer(&rd), payload.get(..n).unwrap().to_vec());
}

#[test]
fn pipe_input_is_syscall_error() {
    // The input must be a regular file: a pipe end is rejected with the
    // syscall's errno, surfacing as `Syscall`.
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    let (sock, _peer) = sys::net::socketpair().unwrap();
    let e = sendfile_exec(&cfg(Some(11)), &rd, &sock).unwrap_err();
    assert!(matches!(e.current_context(), BuiltinError::Syscall));
}
