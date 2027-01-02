#![cfg_attr(test, allow(clippy::unwrap_used))]

use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::Report;
use std::ffi::CString;
use sys::fcntl::O_RDONLY;
use sys::shellfd::TAG_MAX;
use testutil::scratch;

#[test]
fn test_openat2_exec() {
    let dir = scratch("test-openat2-sameas-exec");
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
    let dir = scratch("test-openat2-sameas-match");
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
    let dir = scratch("test-openat2-sameas-mismatch");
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
            matches!(e.current_context(), sys::RecvFdError::WouldBlock),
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

fn assert_invalid_arg_msg(args: &[&str], expected: &str) {
    with_args(args, |a| {
        let Err(e) = builtins::openat2::parse::openat2_parse(a, false) else {
            panic!("expected Err");
        };
        assert!(
            matches!(e.current_context(), BuiltinError::InvalidArgument(msg) if *msg == expected),
            "expected InvalidArgument({expected:?}), got {}",
            e.current_context()
        );
    });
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

// --- `--resolve` errno pins --------------------------------------------------

/// The `SyscallError`'s errno, wherever it sits in the report's chain — the
/// shape `tests/unlinkat.rs` carries. Duplicated locally: moving it into
/// `testutil` would be a source change with its own mutants map for no gain.
fn errno_of(e: &Report<BuiltinError>) -> i32 {
    let se = e
        .downcast_ref::<sys::SyscallError>()
        .unwrap_or_else(|| panic!("no SyscallError in chain: {e}"));
    se.errno()
}

/// Linux `EXDEV`: `sys::errno` carries `ELOOP` but no `EXDEV`, and `libc` is not
/// a `builtins` dependency, so the value stays local (as `unlinkat.rs` does).
const EXDEV: i32 = 18;

/// Runs `openat2` on `args` and returns the errno of its failure; panics if the
/// builtin succeeds — every row here is a failure, and the ok/control rows live
/// at the syscall layer (`unsafe/sys/tests/openat2.rs`), which keeps the builtin
/// rows to one assertion each.
fn exec_errno(args: &[&str]) -> i32 {
    let owned: Vec<CString> = args.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    let cfg = builtins::openat2::parse::openat2_parse(&refs, false).unwrap();

    let (shell_a, shell_b) = sys::net::socketpair().unwrap();
    shell_a.verify().unwrap();
    shell_b.verify().unwrap();
    sys::shellfd::set_capture_active(true);
    shell_a.export().unwrap();
    let shell_sock = shell_a.try_clone().unwrap();
    drop(shell_a);

    match builtins::openat2::openat2_exec(&cfg, &shell_sock) {
        Err(e) => errno_of(&e),
        Ok(()) => {
            let mut tag = [0u8; TAG_MAX];
            match shell_b.recv_fd(&mut tag, sys::Pid::from_raw(std::process::id() as i32)) {
                Ok(_) => panic!("expected Err, the builtin succeeded"),
                Err(e) => panic!("expected Err, the builtin succeeded: {e}"),
            }
        }
    }
}

/// `--resolve RESOLVE_NO_SYMLINKS` reaches the kernel as bit 2 (the uapi value)
/// and rejects a symlink component with `ELOOP`. This pins the name's
/// *behaviour* end to end — the name table and the builtin's `resolve` wiring —
/// not only the parsed value (task #735).
#[test]
fn resolve_no_symlinks_at_the_builtin_is_eloop() {
    let dir = scratch("openat2-resolve-symlinks");
    std::fs::write(dir.join("f"), b"").unwrap();
    std::os::unix::fs::symlink("f", dir.join("link_rel")).unwrap();
    let link = dir.join("link_rel");
    let args = ["--resolve", "RESOLVE_NO_SYMLINKS", link.to_str().unwrap()];
    assert_eq!(exec_errno(&args), sys::errno::ELOOP);
}

/// `--resolve RESOLVE_NO_XDEV` reaches the kernel as bit 0 and rejects a path
/// that crosses a mount point with `EXDEV`. The crossing is `/proc` (always a
/// separate mount, no setup needed); `RESOLVE_NO_SYMLINKS` on the same name
/// would be `ELOOP`, so the two names cannot be swapped unnoticed (task #735).
#[test]
fn resolve_no_xdev_at_the_builtin_is_exdev() {
    let args = ["--resolve", "RESOLVE_NO_XDEV", "/proc/self/cmdline"];
    assert_eq!(exec_errno(&args), EXDEV);
}

/// `--resolve RESOLVE_BENEATH` reaches the kernel as bit 8 and rejects a `..`
/// that leaves the starting directory with `EXDEV` (task #735).
#[test]
fn resolve_beneath_at_the_builtin_is_exdev() {
    let args = ["--resolve", "RESOLVE_BENEATH", ".."];
    assert_eq!(exec_errno(&args), EXDEV);
}

/// `--resolve RESOLVE_NO_MAGICLINKS` reaches the kernel as bit 1 and rejects a
/// procfs magiclink (`/proc/self/fd/N`) with `ELOOP` (task #735). The control
/// (the same name with no flag) opens fine at the syscall layer, so a missing
/// `/proc` cannot pass this row silently.
#[test]
fn resolve_no_magiclinks_at_the_builtin_is_eloop() {
    let dir = scratch("openat2-resolve-magiclinks");
    std::fs::write(dir.join("f"), b"").unwrap();
    let cfile = CString::new(dir.join("f").to_str().unwrap()).unwrap();
    let keep = sys::openat2::open(&cfile, O_RDONLY).unwrap();
    let cdir = CString::new("/proc/self/fd").unwrap();
    let fd_dir = sys::openat2::open(&cdir, sys::fcntl::O_DIRECTORY).unwrap();
    let dirfd_num = fd_dir.export().unwrap().as_raw().to_string();
    let magiclink = keep.as_raw().to_string();
    let args = [
        "--dirfd",
        &dirfd_num,
        "--resolve",
        "RESOLVE_NO_MAGICLINKS",
        &magiclink,
    ];
    assert_eq!(exec_errno(&args), sys::errno::ELOOP);
}

#[test]
fn missing_path_reports_path() {
    assert_invalid_arg_msg(&["--flags", "O_RDONLY"], "path");
}

#[test]
fn empty_path_reports_path() {
    assert_invalid_arg_msg(&[""], "path");
}

#[test]
fn creat_without_mode_gets_create_mode_default() {
    with_args(&["--flags", "O_CREAT", "f"], |a| {
        let Ok(cfg) = builtins::openat2::parse::openat2_parse(a, false) else {
            panic!("expected Ok");
        };
        assert_eq!(cfg.how.mode, u64::from(builtins::mode::CREATE_MODE));
    });
}

/// `O_DIRECTORY` alone is not creating: `O_TMPFILE` folds in `O_DIRECTORY`,
/// so a bare bit test would default a directory open's mode and the kernel
/// would reject the non-zero mode (regression pin).
#[test]
fn directory_without_mode_keeps_zero_mode() {
    with_args(&["--flags", "O_DIRECTORY", "."], |a| {
        let Ok(cfg) = builtins::openat2::parse::openat2_parse(a, false) else {
            panic!("expected Ok");
        };
        assert_eq!(cfg.how.mode, 0);
    });
    with_dirfd(|d| {
        strict_parse_ok(&["--dirfd", d, "--flags", "O_DIRECTORY", "."], |cfg| {
            assert_eq!(cfg.how.mode, 0);
        });
    });
}

#[test]
fn tmpfile_without_mode_gets_create_mode_default() {
    with_args(&["--flags", "O_RDWR|O_TMPFILE", "."], |a| {
        let Ok(cfg) = builtins::openat2::parse::openat2_parse(a, false) else {
            panic!("expected Ok");
        };
        assert_eq!(cfg.how.mode, u64::from(builtins::mode::CREATE_MODE));
        assert_eq!(
            cfg.how.flags & (sys::fcntl::O_TMPFILE as u64),
            sys::fcntl::O_TMPFILE as u64
        );
    });
}

#[test]
fn tmpfile_with_explicit_mode_keeps_it() {
    with_args(&["--flags", "O_TMPFILE", "--mode", "600", "."], |a| {
        let Ok(cfg) = builtins::openat2::parse::openat2_parse(a, false) else {
            panic!("expected Ok");
        };
        assert_eq!(cfg.how.mode, 0o600);
    });
}

/// Strict bans an implicit permission for `O_TMPFILE` just as for `O_CREAT`.
#[test]
fn strict_requires_mode_for_o_tmpfile() {
    with_dirfd(|d| {
        strict_parse(&["--dirfd", d, "--flags", "O_TMPFILE", "."], |e| {
            assert!(matches!(e, BuiltinError::StrictRequiresMode));
        });
    });
}

#[test]
fn strict_allows_o_tmpfile_with_mode() {
    with_dirfd(|d| {
        strict_parse_ok(
            &["--dirfd", d, "--flags", "O_TMPFILE", "--mode", "600", "."],
            |cfg| {
                assert_eq!(cfg.how.mode, 0o600);
            },
        );
    });
}
