#![cfg_attr(test, allow(clippy::unwrap_used))]

use builtins::error::BuiltinError;
use core::ffi::CStr;
use std::ffi::CString;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use sys::fcntl::O_RDONLY;
use sys::shellfd::TAG_MAX;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop. pid + counter is
/// unique among *live* processes only, so the scratch must die with its
/// process: pids are recycled, and a dir that outlives its process is a later
/// run's inherited dir with that run's files in it (LESSONS, task #255; sweep
/// task #342). Removal is `.ok()`-tolerant: teardown never panics, and it runs
/// on a failing test's unwind, which is exactly the test that used to leak.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[test]
fn test_openat2_exec() {
    let dir = scratch("exec");
    let file_path = dir.join("testfile");
    std::fs::write(&file_path, b"hello\n").unwrap();

    let cpath = std::ffi::CString::new(file_path.to_str().unwrap()).unwrap();
    let before = sys::stat::stat(&cpath).unwrap();

    // Create a socket to use as the shell fd
    let (shell_a, shell_b) = sys::net::socketpair().unwrap();
    shell_a.verify().unwrap();
    shell_b.verify().unwrap();
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().unwrap();
    let shell_sock = shell_a.try_clone().unwrap();
    drop(shell_a);

    let cfg = builtins::openat2::parse::openat2_parse(&[cpath.as_c_str()], false).unwrap();
    builtins::openat2::openat2_exec(&cfg, &shell_sock).unwrap();

    let mut tag = [0u8; TAG_MAX];
    let (fd, _tag) = receiver
        .recv_fd(&mut tag, sys::Pid::from_raw(std::process::id() as i32))
        .unwrap();
    fd.verify().unwrap();

    let after = fd.fstat().unwrap();
    assert_eq!(before, after);

    drop(fd);
    drop(receiver);
}

/// An open, CLOEXEC-clear fd number that `ImportedFd::try_from` accepts.
fn numeric_fd() -> (CString, sys::ExportedFd) {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    rd.verify().unwrap();
    wr.verify().unwrap();
    let exported = rd.export().unwrap();
    exported.verify().unwrap();
    let s = CString::new(format!("{}", exported.as_raw())).unwrap();
    (s, exported)
}

/// A pid + counter scratch dir named after `name`, removed when the test's
/// guard drops.
fn scratch(name: &str) -> Scratch {
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fdshell-test-openat2-sameas-{name}-{}-{}",
        std::process::id(),
        c
    ));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

#[test]
fn help_long() {
    with_args(
        &["--help"],
        |a| match builtins::openat2::parse::openat2_parse(a, false) {
            Err(e) => assert!(matches!(e.current_context(), BuiltinError::Help)),
            _ => panic!("expected Err"),
        },
    );
}

#[test]
fn help_short() {
    with_args(&["-h"], |a| {
        match builtins::openat2::parse::openat2_parse(a, false) {
            Err(e) => assert!(matches!(e.current_context(), BuiltinError::Help)),
            _ => panic!("expected Err"),
        }
    });
}

#[test]
fn empty_args() {
    with_args(&[], |a| {
        match builtins::openat2::parse::openat2_parse(a, false) {
            Err(e) => assert!(matches!(e.current_context(), BuiltinError::Help)),
            _ => panic!("expected Err"),
        }
    });
}

#[test]
fn parse_same_as_numeric() {
    let (num, _fd) = numeric_fd();
    let cpath = CString::new("x").unwrap();
    let args = [c"--same-as", num.as_c_str(), cpath.as_c_str()];
    let cfg = builtins::openat2::parse::openat2_parse(&args, false).unwrap();
    assert!(cfg.dirfd.is_none());
    assert_eq!(cfg.same_as.map(|f| f.as_raw()), Some(_fd.as_raw()));
}

#[test]
fn parse_same_as_rejects_non_numeric() {
    let cpath = CString::new("x").unwrap();
    let cases: &[&CStr] = &[
        c"--same-as=AT_FDCWD",
        c"--same-as", // no value
        c"--same-as=abc",
    ];
    for c in cases {
        let args = [c, cpath.as_c_str()];
        match builtins::openat2::parse::openat2_parse(&args, false) {
            Err(e) => assert!(
                matches!(e.current_context(), BuiltinError::InvalidArgument(_)),
                "unexpected error: {e}"
            ),
            _ => panic!("expected Err for {c:?}"),
        }
    }
}

#[test]
fn test_openat2_exec_same_as_match() {
    let dir = scratch("match");
    let a = dir.join("a");
    std::fs::write(&a, b"aaa").unwrap();
    let ca = CString::new(a.to_str().unwrap()).unwrap();
    let before = sys::stat::stat(&ca).unwrap();

    // Reference fd: a, exported so its number is CLOEXEC-clear.
    let ref_local = sys::openat2::open(&ca, O_RDONLY).unwrap();
    let ref_fd = ref_local.export().unwrap();
    let num = CString::new(format!("{}", ref_fd.as_raw())).unwrap();

    let (shell_a, shell_b) = sys::net::socketpair().unwrap();
    shell_a.verify().unwrap();
    shell_b.verify().unwrap();
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().unwrap();
    let shell_sock = shell_a.try_clone().unwrap();
    drop(shell_a);

    let args = [c"--same-as", num.as_c_str(), ca.as_c_str()];
    let cfg = builtins::openat2::parse::openat2_parse(&args, false).unwrap();
    builtins::openat2::openat2_exec(&cfg, &shell_sock).unwrap();

    let mut tag = [0u8; TAG_MAX];
    let (fd, _tag) = receiver
        .recv_fd(&mut tag, sys::Pid::from_raw(std::process::id() as i32))
        .unwrap();
    fd.verify().unwrap();
    assert_eq!(fd.fstat().unwrap(), before);

    drop(fd);
    drop(receiver);
}

#[test]
fn test_openat2_exec_same_as_mismatch_sends_nothing() {
    let dir = scratch("mismatch");
    let a = dir.join("a");
    let b = dir.join("b");
    std::fs::write(&a, b"aaa").unwrap();
    std::fs::write(&b, b"bbb").unwrap();
    let (ca, cb) = (
        CString::new(a.to_str().unwrap()).unwrap(),
        CString::new(b.to_str().unwrap()).unwrap(),
    );

    // Reference fd names `a`; the path is `b` (same device, different inode).
    let ref_local = sys::openat2::open(&ca, O_RDONLY).unwrap();
    let ref_fd = ref_local.export().unwrap();
    let num = CString::new(format!("{}", ref_fd.as_raw())).unwrap();

    let (shell_a, shell_b) = sys::net::socketpair().unwrap();
    shell_a.verify().unwrap();
    shell_b.verify().unwrap();
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().unwrap();
    let shell_sock = shell_a.try_clone().unwrap();
    drop(shell_a);

    let args = [c"--same-as", num.as_c_str(), cb.as_c_str()];
    let cfg = builtins::openat2::parse::openat2_parse(&args, false).unwrap();
    let e = builtins::openat2::openat2_exec(&cfg, &shell_sock).unwrap_err();
    assert!(
        matches!(e.current_context(), BuiltinError::SameAsMismatch),
        "unexpected error: {e}"
    );

    // The opened fd was dropped before `send_fd`: nothing was sent.
    // (The socket is non-blocking, so a queued fd would have been received.)
    let mut tag = [0u8; TAG_MAX];
    let r = receiver.recv_fd(&mut tag, sys::Pid::from_raw(std::process::id() as i32));
    match r {
        Ok(_) => panic!("no fd must be sent on mismatch"),
        Err(e) => assert!(
            matches!(e.current_context(), sys::RecvFdError::Closed),
            "no fd must be sent on mismatch: {e}"
        ),
    }

    drop(receiver);
}

// --- strict (capability) mode ------------------------------------------------

fn with_args<F: FnOnce(&[&CStr])>(strings: &[&str], f: F) {
    let owned: Vec<CString> = strings.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    f(&refs);
}

fn with_dirfd<R, F: FnOnce(&str) -> R>(f: F) -> R {
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    rd.verify().unwrap();
    let s = rd.export().unwrap().as_raw().to_string();
    f(&s)
}

/// Parses `args` in strict mode and hands the error context to `f`; panics if
/// the parse succeeds.
fn strict_parse(args: &[&str], f: impl FnOnce(&BuiltinError)) {
    with_args(args, |a| {
        match builtins::openat2::parse::openat2_parse(a, true) {
            Err(e) => f(e.current_context()),
            _ => panic!("expected Err"),
        }
    });
}

/// Parses `args` in strict mode and hands the config to `f`; panics on Err.
fn strict_parse_ok<F: FnOnce(&builtins::openat2::parse::Openat2Config)>(args: &[&str], f: F) {
    with_args(args, |a| {
        match builtins::openat2::parse::openat2_parse(a, true) {
            Ok(cfg) => f(&cfg),
            Err(e) => panic!("expected Ok, got Err({e})"),
        }
    });
}

#[test]
fn strict_bans_missing_dirfd() {
    strict_parse(&["--flags", "O_RDONLY", "f"], |e| {
        assert!(matches!(e, BuiltinError::StrictRequiresDirfd));
    });
}

#[test]
fn strict_bans_absolute_path() {
    with_dirfd(|d| {
        strict_parse(&["--dirfd", d, "/abs"], |e| {
            assert!(matches!(e, BuiltinError::StrictAbsolutePath));
        });
    });
}

/// Strict bans an implicit permission: an `O_CREAT` open with an explicit
/// `--dirfd` but no `--mode` is refused (the mode ban, not the dirfd ban).
#[test]
fn strict_requires_mode_for_o_creat() {
    with_dirfd(|d| {
        strict_parse(&["--dirfd", d, "--flags", "O_CREAT", "f"], |e| {
            assert!(matches!(e, BuiltinError::StrictRequiresMode));
        });
    });
}

#[test]
fn strict_allows_o_creat_with_mode() {
    with_dirfd(|d| {
        strict_parse_ok(
            &["--dirfd", d, "--flags", "O_CREAT", "--mode", "644", "f"],
            |cfg| {
                assert_eq!(cfg.how.mode, 0o644);
            },
        );
    });
}

/// A non-creating open needs no `--mode`: the kernel ignores it without
/// `O_CREAT`, so strict must not ban it (kills the `!creating` arm).
#[test]
fn strict_allows_non_creat_without_mode() {
    with_dirfd(|d| {
        strict_parse_ok(&["--dirfd", d, "--flags", "O_RDONLY", "f"], |cfg| {
            assert_eq!(cfg.how.mode, 0);
        });
    });
}
