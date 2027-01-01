#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;

use core::ffi::CStr;
use error_stack::Report;
use sys::ShortCStr;

use crate::error::BuiltinError;

use super::parse::{SpliceConfig, splice_parse};

/// Build the substituted `refs` (command line, checked for `--help`) and the
/// expanded `args` (the `%var` tokens, so `%` is intact), then parse.
fn parse(args: &[&str]) -> Result<SpliceConfig, Report<BuiltinError>> {
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&CStr> = cs.iter().map(|s| s.as_c_str()).collect();
    let origs: Vec<ShortCStr> = args
        .iter()
        .map(|a| ShortCStr::from_vec(a.as_bytes().to_vec()).unwrap())
        .collect();
    splice_parse(&refs, &origs)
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
    assert_eq!(cfg.flags, 0);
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
fn parses_flag_by_name() {
    let cfg = parse(&["%in", "%out", "--flags", "SPLICE_F_MOVE"]).unwrap();
    assert_eq!(cfg.flags, sys::splice::SPLICE_F_MOVE);
}

#[test]
fn parses_flag_equals_form() {
    let cfg = parse(&["%in", "%out", "--flags=SPLICE_F_MORE"]).unwrap();
    assert_eq!(cfg.flags, sys::splice::SPLICE_F_MORE);
}

#[test]
fn parses_repeatable_flags() {
    let cfg = parse(&[
        "%in",
        "%out",
        "--flags",
        "SPLICE_F_MOVE",
        "--flags=SPLICE_F_NONBLOCK",
    ])
    .unwrap();
    assert_eq!(
        cfg.flags,
        sys::splice::SPLICE_F_MOVE | sys::splice::SPLICE_F_NONBLOCK
    );
}

#[test]
fn parses_flag_hex() {
    let cfg = parse(&["%in", "%out", "--flags", "0x2"]).unwrap();
    assert_eq!(cfg.flags, sys::splice::SPLICE_F_NONBLOCK);
}

#[test]
fn flags_may_precede_positionals() {
    let cfg = parse(&["--flags", "SPLICE_F_MOVE", "%in", "%out", "3"]).unwrap();
    assert_eq!(cfg.flags, sys::splice::SPLICE_F_MOVE);
    assert_eq!(cfg.count, Some(3));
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

#[test]
fn unknown_flag_is_invalid_argument() {
    assert!(is(
        &parse(&["%in", "%out", "--flags", "SPLICE_F_GIFT"]).unwrap_err(),
        "flags"
    ));
}

#[test]
fn bad_hex_flag_is_invalid_argument() {
    assert!(is(
        &parse(&["%in", "%out", "--flags", "0xzz"]).unwrap_err(),
        "flags"
    ));
}

#[test]
fn bare_hex_flag_is_invalid_argument() {
    assert!(is(
        &parse(&["%in", "%out", "--flags", "0x"]).unwrap_err(),
        "flags"
    ));
}

#[test]
fn short_flag_is_invalid_argument() {
    assert!(is(&parse(&["%in", "%out", "-x"]).unwrap_err(), "flag"));
}

#[test]
fn missing_flag_value_is_invalid_arg() {
    assert!(is(&parse(&["%in", "%out", "--flags"]).unwrap_err(), "arg"));
}

// ---------------------------------------------------------------------------
// Exec path (`splice_exec`): driven with real `LocalFds` — regular files
// via openat2, pipes via `pipe2`.
// ---------------------------------------------------------------------------

use std::path::Path;

use sys::fcntl::{O_CREAT, O_NONBLOCK, O_RDONLY, O_TRUNC, O_WRONLY};
use testutil::Scratch;

use super::splice_exec;
use sys::LocalFd;

fn scratch() -> Scratch {
    testutil::scratch("splice")
}

/// A config naming `%in`/`%out`, with an explicit optional count and flags.
fn cfg(count: Option<u64>, flags: u32) -> SpliceConfig {
    SpliceConfig {
        in_var: ShortCStr::from_vec(b"%in".to_vec()).unwrap(),
        out_var: ShortCStr::from_vec(b"%out".to_vec()).unwrap(),
        count,
        flags,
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

fn read_pipe(fd: &LocalFd) -> Vec<u8> {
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
fn moves_file_to_pipe() {
    let scratch = scratch();
    let in_fd = source(&scratch.join("src"), b"hello world");
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let n = splice_exec(&cfg(Some(11), 0), &in_fd, &wr).unwrap();
    assert_eq!(n, 11);
    drop(wr);
    assert_eq!(read_pipe(&rd), b"hello world");
}

#[test]
fn moves_pipe_to_file() {
    let scratch = scratch();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    drop(wr);
    let out_fd = dest(&scratch.join("dst"));
    let n = splice_exec(&cfg(Some(11), 0), &rd, &out_fd).unwrap();
    assert_eq!(n, 11);
    assert_eq!(contents(&scratch.join("dst")), b"hello world");
}

#[test]
fn moves_pipe_to_pipe() {
    let (rd1, wr1) = sys::pipe::pipe2(0).unwrap();
    let (rd2, wr2) = sys::pipe::pipe2(0).unwrap();
    wr1.write_all(b"hello world").unwrap();
    drop(wr1);
    let n = splice_exec(&cfg(Some(11), sys::splice::SPLICE_F_MOVE), &rd1, &wr2).unwrap();
    assert_eq!(n, 11);
    drop(wr2);
    assert_eq!(read_pipe(&rd2), b"hello world");
}

#[test]
fn explicit_count_smaller_than_available() {
    let scratch = scratch();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    drop(wr);
    let out_fd = dest(&scratch.join("dst"));
    let n = splice_exec(&cfg(Some(5), 0), &rd, &out_fd).unwrap();
    assert_eq!(n, 5);
    assert_eq!(contents(&scratch.join("dst")), b"hello");
}

#[test]
fn omitted_count_runs_to_eof() {
    let scratch = scratch();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    drop(wr);
    let out_fd = dest(&scratch.join("dst"));
    let n = splice_exec(&cfg(None, 0), &rd, &out_fd).unwrap();
    assert_eq!(n, 11);
    assert_eq!(contents(&scratch.join("dst")), b"hello world");
}

#[test]
fn explicit_zero_count_moves_nothing() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    assert_eq!(splice_exec(&cfg(Some(0), 0), &rd, &wr).unwrap(), 0);
    drop(wr);
    assert_eq!(read_pipe(&rd), b"hello world");
}

#[test]
fn short_return_is_up_to_count_not_error() {
    // Fewer bytes than `COUNT` are available: the loop sees a short
    // return then `0` (writer closed) and reports what moved.
    let scratch = scratch();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    drop(wr);
    let out_fd = dest(&scratch.join("dst"));
    let n = splice_exec(&cfg(Some(100), 0), &rd, &out_fd).unwrap();
    assert_eq!(n, 11);
    assert_eq!(contents(&scratch.join("dst")), b"hello world");
}

#[test]
fn nonblock_flag_executes() {
    let scratch = scratch();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello world").unwrap();
    drop(wr);
    let out_fd = dest(&scratch.join("dst"));
    let n = splice_exec(&cfg(Some(11), sys::splice::SPLICE_F_NONBLOCK), &rd, &out_fd).unwrap();
    assert_eq!(n, 11);
}

#[test]
fn nonblock_empty_pipe_reports_zero() {
    // `SPLICE_F_NONBLOCK` on an empty pipe answers `EAGAIN`, not `0`:
    // treated as done, printing nothing moved.
    let scratch = scratch();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let out_fd = dest(&scratch.join("dst"));
    let n = splice_exec(&cfg(Some(10), sys::splice::SPLICE_F_NONBLOCK), &rd, &out_fd).unwrap();
    assert_eq!(n, 0);
    assert_eq!(contents(&scratch.join("dst")), b"");
    drop(wr);
}

#[test]
fn nonblock_partial_then_eagain_reports_moved() {
    // Fewer bytes than `COUNT` are available and the writer stays
    // open: after moving them, `SPLICE_F_NONBLOCK` answers `EAGAIN`,
    // which must report the bytes moved, not fail with nothing printed.
    let scratch = scratch();
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write_all(b"hello\n").unwrap();
    let out_fd = dest(&scratch.join("dst"));
    let n = splice_exec(&cfg(Some(10), sys::splice::SPLICE_F_NONBLOCK), &rd, &out_fd).unwrap();
    assert_eq!(n, 6);
    assert_eq!(contents(&scratch.join("dst")), b"hello\n");
    drop(wr);
}

#[test]
fn o_nonblock_empty_pipe_reports_zero() {
    // An `O_NONBLOCK` fd (without `SPLICE_F_NONBLOCK`) answers
    // `EAGAIN` the same way.
    let scratch = scratch();
    let (rd, wr) = sys::pipe::pipe2(O_NONBLOCK).unwrap();
    let out_fd = dest(&scratch.join("dst"));
    assert_eq!(splice_exec(&cfg(Some(10), 0), &rd, &out_fd).unwrap(), 0);
    assert_eq!(contents(&scratch.join("dst")), b"");
    drop(wr);
}

#[test]
fn large_payload_loops_past_chunk() {
    // 70 KiB exceeds one `CHUNK` request and the pipe capacity, so the
    // loop must iterate while a reader thread drains the pipe.
    let scratch = scratch();
    let payload: Vec<u8> = (0..70_000u32)
        .map(|i| b'a' + u8::try_from(i % 26).unwrap())
        .collect();
    let in_fd = source(&scratch.join("src"), &payload);
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    let reader = std::thread::spawn(move || {
        let mut got = Vec::new();
        loop {
            let mut chunk = [0u8; 8192];
            match rd.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => got.extend(chunk.iter().take(n).copied()),
                Err(_) => break,
            }
        }
        got
    });
    let n = splice_exec(&cfg(None, 0), &in_fd, &wr).unwrap();
    drop(wr);
    assert_eq!(n, payload.len());
    assert_eq!(reader.join().unwrap(), payload);
}

#[test]
fn between_regular_files_is_syscall_error() {
    let scratch = scratch();
    let in_fd = source(&scratch.join("src"), b"hello world");
    let out_fd = dest(&scratch.join("dst"));
    let e = splice_exec(&cfg(Some(11), 0), &in_fd, &out_fd).unwrap_err();
    assert!(matches!(e.current_context(), BuiltinError::Syscall));
}
