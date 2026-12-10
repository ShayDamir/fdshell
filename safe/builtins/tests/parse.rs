#![cfg_attr(test, allow(clippy::unwrap_used))]

use builtins::error::BuiltinError;
use core::ffi::CStr;
use std::ffi::CString;
use sys::fcntl::{
    O_APPEND, O_CLOEXEC, O_CREAT, O_DIRECTORY, O_DSYNC, O_EXCL, O_NOCTTY, O_NOFOLLOW, O_NONBLOCK,
    O_PATH, O_RDONLY, O_RDWR, O_SYNC, O_TRUNC, O_WRONLY,
};

fn with_args<F: FnOnce(&[&CStr])>(strings: &[&str], f: F) {
    let owned: Vec<CString> = strings.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    f(&refs);
}

fn assert_err(args: &[&str], expected: BuiltinError) {
    with_args(args, |a| {
        match builtins::openat2::parse::openat2_parse(a, false) {
            Err(e) => {
                let ctx = e.current_context();
                match (ctx, expected) {
                    (BuiltinError::Help, BuiltinError::Help) => {}
                    (BuiltinError::InvalidArgument(_), BuiltinError::InvalidArgument(_)) => {}
                    _ => panic!("unexpected error: {ctx}"),
                }
            }
            _ => panic!("expected Err"),
        }
    });
}

fn assert_invalid_arg(args: &[&str]) {
    assert_err(args, BuiltinError::InvalidArgument("x"));
}

fn assert_ok<F: FnOnce(&builtins::openat2::parse::Openat2Config)>(args: &[&str], f: F) {
    with_args(args, |a| {
        match builtins::openat2::parse::openat2_parse(a, false) {
            Ok(cfg) => f(&cfg),
            Err(e) => panic!("expected Ok, got Err({e})"),
        }
    });
}

#[test]
fn basic() {
    assert_ok(&["--flags", "O_RDONLY", "package.nix"], |cfg| {
        assert!(cfg.dirfd.is_none());
        assert_eq!(cfg.path.to_bytes(), b"package.nix");
        assert_eq!(cfg.how.flags, 0);
        assert_eq!(cfg.how.mode, 0);
        assert_eq!(cfg.how.resolve, 0);
    });
}

#[test]
fn help_long() {
    assert_err(&["--help"], BuiltinError::Help);
}

#[test]
fn help_short() {
    assert_err(&["-h"], BuiltinError::Help);
}

#[test]
fn empty_args() {
    assert_err(&[], BuiltinError::Help);
}

#[test]
fn dirfd_ateq() {
    assert_ok(&["--dirfd=AT_FDCWD", "x"], |cfg| {
        assert!(cfg.dirfd.is_none());
    });
}

#[test]
fn dirfd_numeric() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    rd.verify().unwrap();
    wr.verify().unwrap();
    let dupfd = rd.export().unwrap();
    dupfd.verify().unwrap();
    let s = format!("{}", dupfd.as_raw());
    assert_ok(&["--dirfd", &s, "x"], |cfg| {
        assert_eq!(cfg.dirfd.as_ref().map(|d| d.as_raw()), Some(dupfd.as_raw()));
    });
}

#[test]
fn eq_syntax() {
    assert_ok(&["--flags=O_CLOEXEC", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_CLOEXEC as u64);
    });
}

#[test]
fn pipe_flags() {
    assert_ok(&["--flags", "O_RDONLY|O_CLOEXEC", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_CLOEXEC as u64);
    });
}

#[test]
fn resolve_or() {
    assert_ok(
        &["--resolve", "RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS", "x"],
        |cfg| {
            // BENEATH (8) | NO_SYMLINKS (4) — the uapi bit values, not the
            // name order (task #229).
            assert_eq!(cfg.how.resolve, 12);
        },
    );
}

#[test]
fn resolve_hex() {
    assert_ok(&["--resolve", "0xff", "x"], |cfg| {
        assert_eq!(cfg.how.resolve, 255);
    });
}

#[test]
fn mode_octal() {
    assert_ok(&["--mode", "644", "x"], |cfg| {
        assert_eq!(cfg.how.mode, 420);
    });
}

#[test]
fn mode_hex() {
    assert_ok(&["--mode", "0x1a4", "x"], |cfg| {
        assert_eq!(cfg.how.mode, 420);
    });
}

#[test]
fn mode_overflow() {
    assert_invalid_arg(&["--mode", "0x100000000", "x"])
}

#[test]
fn mode_boundary() {
    assert_ok(&["--mode", "0xffffffff", "x"], |cfg| {
        assert_eq!(cfg.how.mode, 0xffffffff);
    });
}

/// `O_CREAT` without `--mode` gets the POSIX `open(2)` default instead of the
/// mode-000 file the kernel would otherwise create.
#[test]
fn create_mode_default_applies_to_o_creat() {
    assert_ok(&["--flags", "O_CREAT|O_RDWR", "x"], |cfg| {
        assert_eq!(cfg.how.mode, u64::from(builtins::mode::CREATE_MODE));
    });
    assert_ok(&["--flags", "O_CREAT", "x"], |cfg| {
        assert_eq!(cfg.how.mode, u64::from(builtins::mode::CREATE_MODE));
    });
}

/// The default is a `--mode` default only: without `O_CREAT` the kernel
/// ignores the mode, so it stays 0; an explicit `--mode 0` stays 0.
#[test]
fn create_mode_default_does_not_override() {
    assert_ok(&["--flags", "O_CREAT", "--mode", "0", "x"], |cfg| {
        assert_eq!(cfg.how.mode, 0);
    });
    assert_ok(&["--flags", "O_RDWR", "x"], |cfg| {
        assert_eq!(cfg.how.mode, 0);
    });
    assert_ok(&["--flags", "O_CREAT", "--mode", "600", "x"], |cfg| {
        assert_eq!(cfg.how.mode, 0o600);
    });
}

#[test]
fn bad_flag() {
    assert_invalid_arg(&["--bad", "x"])
}

#[test]
fn short_flag() {
    assert_invalid_arg(&["-f", "O_RDONLY", "x"])
}

#[test]
fn single_short_flag() {
    assert_invalid_arg(&["-x"])
}

#[test]
fn missing_path() {
    assert_invalid_arg(&["--flags", "O_RDONLY"])
}

#[test]
fn extra_path() {
    assert_invalid_arg(&["a", "b"])
}

#[test]
fn empty_path() {
    assert_invalid_arg(&[""])
}

#[test]
fn missing_value() {
    assert_invalid_arg(&["--flags"])
}

#[test]
fn mode_eq() {
    assert_ok(&["--mode=644", "x"], |cfg| {
        assert_eq!(cfg.how.mode, 420);
    });
}

#[test]
fn resolve_eq() {
    assert_ok(&["--resolve=RESOLVE_IN_ROOT", "x"], |cfg| {
        assert_eq!(cfg.how.resolve, 16);
    });
}

#[test]
fn pipe_flags_three() {
    assert_ok(&["--flags", "O_CREAT|O_EXCL|O_RDWR", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_CREAT | O_EXCL | O_RDWR) as u64);
    });
}

#[test]
fn pipe_flags_write_create_append() {
    assert_ok(&["--flags", "O_WRONLY|O_CREAT|O_APPEND", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_WRONLY | O_CREAT | O_APPEND) as u64);
    });
}

#[test]
fn pipe_flags_hex() {
    assert_ok(&["--flags", "0x42", "x"], |cfg| {
        assert_eq!(cfg.how.flags, 0x42u64);
    });
}

#[test]
fn repeated_flags_mixed() {
    assert_ok(
        &["--flags", "O_RDWR|O_CREAT", "--flags", "O_EXCL", "x"],
        |cfg| {
            assert_eq!(cfg.how.flags, (O_RDWR | O_CREAT | O_EXCL) as u64);
        },
    );
}

#[test]
fn pipe_flags_all_names() {
    assert_ok(
        &["--flags", "O_RDWR|O_CREAT|O_EXCL|O_TRUNC|O_APPEND", "x"],
        |cfg| {
            assert_eq!(
                cfg.how.flags,
                (O_RDWR | O_CREAT | O_EXCL | O_TRUNC | O_APPEND) as u64
            );
        },
    );
}

#[test]
fn repeated_flags_individual() {
    assert_ok(
        &[
            "--flags", "O_RDWR", "--flags", "O_CREAT", "--flags", "O_EXCL", "x",
        ],
        |cfg| {
            assert_eq!(cfg.how.flags, (O_RDWR | O_CREAT | O_EXCL) as u64);
        },
    );
}

#[test]
fn pipe_flags_noctty() {
    assert_ok(&["--flags", "O_RDONLY|O_NOCTTY", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_RDONLY | O_NOCTTY) as u64);
    });
}

#[test]
fn pipe_flags_nonblock() {
    assert_ok(&["--flags", "O_RDWR|O_NONBLOCK", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_RDWR | O_NONBLOCK) as u64);
    });
}

#[test]
fn pipe_flags_dsync() {
    assert_ok(&["--flags", "O_WRONLY|O_DSYNC", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_WRONLY | O_DSYNC) as u64);
    });
}

#[test]
fn pipe_flags_sync() {
    assert_ok(&["--flags", "O_WRONLY|O_SYNC", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_WRONLY | O_SYNC) as u64);
    });
}

#[test]
fn pipe_flags_directory() {
    assert_ok(&["--flags", "O_RDONLY|O_DIRECTORY", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_RDONLY | O_DIRECTORY) as u64);
    });
}

#[test]
fn pipe_flags_nofollow() {
    assert_ok(&["--flags", "O_RDONLY|O_NOFOLLOW", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_RDONLY | O_NOFOLLOW) as u64);
    });
}

#[test]
fn pipe_flags_path() {
    assert_ok(&["--flags", "O_PATH|O_NOFOLLOW", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_PATH | O_NOFOLLOW) as u64);
    });
}

#[test]
fn pipe_flags_unknown_name() {
    assert_invalid_arg(&["--flags", "O_BOGUS", "x"]);
}

#[test]
fn pipe_flags_all_remaining() {
    assert_ok(
        &[
            "--flags",
            "O_RDWR|O_CREAT|O_EXCL|O_TRUNC|O_APPEND|O_NONBLOCK|O_DSYNC|O_DIRECTORY|O_NOFOLLOW|O_SYNC|O_NOCTTY",
            "x",
        ],
        |cfg| {
            assert_eq!(
                cfg.how.flags,
                (O_RDWR
                    | O_CREAT
                    | O_EXCL
                    | O_TRUNC
                    | O_APPEND
                    | O_NONBLOCK
                    | O_DSYNC
                    | O_DIRECTORY
                    | O_NOFOLLOW
                    | O_SYNC
                    | O_NOCTTY) as u64
            );
        },
    );
}

#[test]
fn pipe_flags_single_noctty() {
    assert_ok(&["--flags", "O_NOCTTY", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_NOCTTY as u64);
    });
}

#[test]
fn pipe_flags_single_nonblock() {
    assert_ok(&["--flags", "O_NONBLOCK", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_NONBLOCK as u64);
    });
}

#[test]
fn pipe_flags_single_dsync() {
    assert_ok(&["--flags", "O_DSYNC", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_DSYNC as u64);
    });
}

#[test]
fn pipe_flags_single_sync() {
    assert_ok(&["--flags", "O_SYNC", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_SYNC as u64);
    });
}

#[test]
fn pipe_flags_single_directory() {
    assert_ok(&["--flags", "O_DIRECTORY", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_DIRECTORY as u64);
    });
}

#[test]
fn pipe_flags_single_nofollow() {
    assert_ok(&["--flags", "O_NOFOLLOW", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_NOFOLLOW as u64);
    });
}

#[test]
fn path_shorthand() {
    assert_ok(&["--path", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_PATH as u64);
    });
}

#[test]
fn path_shorthand_combines() {
    assert_ok(&["--path", "--flags", "O_NOFOLLOW", "x"], |cfg| {
        assert_eq!(cfg.how.flags, (O_PATH | O_NOFOLLOW) as u64);
    });
}

#[test]
fn path_shorthand_repeat() {
    assert_ok(&["--path", "--path", "x"], |cfg| {
        assert_eq!(cfg.how.flags, O_PATH as u64);
    });
}

#[test]
fn path_shorthand_eq_rejected() {
    assert_invalid_arg(&["--path=1", "x"]);
}

// --- strict (capability) mode matrix -----------------------------------------

/// Runs `f` with a live numeric fd (a pipe end) usable as an explicit
/// `--dirfd`; the pipe is held open for the duration of `f`.
fn with_dirfd<R, F: FnOnce(&str) -> R>(f: F) -> R {
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    rd.verify().unwrap();
    let s = rd.export().unwrap().as_raw().to_string();
    f(&s)
}

/// Parses `args` (plus an optional `--dirfd`) in strict mode and hands the
/// error context to `f`; panics if the parse succeeds.
fn strict_parse(args: &[&str], dirfd: Option<&str>, f: impl FnOnce(&BuiltinError)) {
    let args: Vec<&str> = dirfd
        .map(|d| vec!["--dirfd", d])
        .unwrap_or_default()
        .into_iter()
        .chain(args.iter().copied())
        .collect();
    let owned: Vec<CString> = args.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    match builtins::openat2::parse::openat2_parse(&refs, true) {
        Err(e) => f(e.current_context()),
        _ => panic!("expected Err"),
    }
}

#[test]
fn strict_bans_missing_dirfd_relative() {
    strict_parse(&["rel"], None, |e| {
        assert!(matches!(e, BuiltinError::StrictRequiresDirfd));
    });
}

#[test]
fn strict_bans_missing_dirfd_absolute() {
    // The dirfd ban fires before the absolute-path ban.
    strict_parse(&["/abs"], None, |e| {
        assert!(matches!(e, BuiltinError::StrictRequiresDirfd));
    });
}

#[test]
fn strict_bans_absolute_path() {
    with_dirfd(|d| {
        strict_parse(&["/abs"], Some(d), |e| {
            assert!(matches!(e, BuiltinError::StrictAbsolutePath));
        });
    });
}

#[test]
fn strict_allows_explicit_dirfd_relative() {
    with_dirfd(|d| {
        with_args(&["--dirfd", d, "rel"], |a| {
            let cfg = builtins::openat2::parse::openat2_parse(a, true).unwrap();
            assert!(cfg.dirfd.is_some());
            assert_eq!(cfg.path.to_bytes(), b"rel");
        });
    });
}

#[test]
fn non_strict_allows_missing_dirfd() {
    for path in ["rel", "/abs"] {
        with_args(&[path], |a| {
            let cfg = builtins::openat2::parse::openat2_parse(a, false).unwrap();
            assert!(cfg.dirfd.is_none());
        });
    }
}

#[test]
fn non_strict_allows_explicit_dirfd_absolute() {
    with_dirfd(|d| {
        with_args(&["--dirfd", d, "/abs"], |a| {
            let cfg = builtins::openat2::parse::openat2_parse(a, false).unwrap();
            assert!(cfg.dirfd.is_some());
            assert_eq!(cfg.path.to_bytes(), b"/abs");
        });
    });
}
