#![cfg_attr(test, allow(clippy::unwrap_used))]

use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::Report;
use std::ffi::CString;
use testutil::scratch;

#[test]
fn test_linkat_exec_named() {
    let dir = scratch("test-linkat-exec");
    let old_path = dir.join("old.txt");
    let new_path = dir.join("new.txt");
    std::fs::write(&old_path, "hello").unwrap();

    let old_cs = CString::new(old_path.to_str().unwrap()).unwrap();
    let new_cs = CString::new(new_path.to_str().unwrap()).unwrap();
    let args = [old_cs.as_c_str(), new_cs.as_c_str()];
    let cfg = builtins::linkat::parse::linkat_parse(&args, false).unwrap();
    builtins::linkat::linkat_exec(&cfg).unwrap();

    assert_eq!(std::fs::read_to_string(&old_path).unwrap(), "hello");
    assert_eq!(std::fs::read_to_string(&new_path).unwrap(), "hello");
}

fn with_args<F: FnOnce(&[&CStr])>(strings: &[&str], f: F) {
    let owned: Vec<CString> = strings.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    f(&refs);
}

fn assert_err(args: &[&str], expected: BuiltinError) {
    with_args(args, |a| {
        match builtins::linkat::parse::linkat_parse(a, false) {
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

fn assert_ok<F: FnOnce(&builtins::linkat::parse::LinkatConfig)>(args: &[&str], f: F) {
    with_args(args, |a| {
        match builtins::linkat::parse::linkat_parse(a, false) {
            Ok(cfg) => f(&cfg),
            Err(e) => panic!("expected Ok, got Err({e})"),
        }
    });
}

#[test]
fn basic() {
    assert_ok(&["old", "new"], |cfg| {
        assert!(cfg.olddirfd.is_none());
        assert!(cfg.newdirfd.is_none());
        assert_eq!(cfg.oldpath.to_bytes(), b"old");
        assert_eq!(cfg.newpath.to_bytes(), b"new");
        assert_eq!(cfg.flags, 0);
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
fn bad_flag() {
    assert_invalid_arg(&["--bad", "x", "y"])
}

#[test]
fn short_flag_as_path() {
    assert_invalid_arg(&["-x", "y"])
}

#[test]
fn missing_oldpath() {
    assert_invalid_arg(&["--flags", "AT_EMPTY_PATH"]);
}

#[test]
fn missing_newpath() {
    assert_invalid_arg(&["old"])
}

#[test]
fn extra_path() {
    assert_invalid_arg(&["a", "b", "c"]);
}

#[test]
fn empty_oldpath_accepted() {
    assert_ok(&["--flags", "AT_EMPTY_PATH", "", "new"], |cfg| {
        assert_eq!(cfg.oldpath.to_bytes(), b"");
        assert_eq!(cfg.newpath.to_bytes(), b"new");
        assert_eq!(cfg.flags, sys::fcntl::AT_EMPTY_PATH);
    });
}

#[test]
fn empty_newpath() {
    assert_invalid_arg(&["old", ""]);
}

#[test]
fn missing_value() {
    assert_invalid_arg(&["--flags", "--olddirfd", "5", "a", "b"]);
}

#[test]
fn olddirfd_ateq() {
    assert_ok(&["--olddirfd=AT_FDCWD", "old", "new"], |cfg| {
        assert!(cfg.olddirfd.is_none());
    });
}

#[test]
fn olddirfd_numeric() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    rd.verify().unwrap();
    wr.verify().unwrap();
    let dupfd = rd.export().unwrap();
    dupfd.verify().unwrap();
    let s = format!("{}", dupfd.as_raw());
    assert_ok(&["--olddirfd", &s, "old", "new"], |cfg| {
        assert_eq!(
            cfg.olddirfd.as_ref().map(|d| d.as_raw()),
            Some(dupfd.as_raw())
        );
    });
}

#[test]
fn newdirfd_ateq() {
    assert_ok(&["--newdirfd=AT_FDCWD", "old", "new"], |cfg| {
        assert!(cfg.newdirfd.is_none());
    });
}

#[test]
fn newdirfd_numeric() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    rd.verify().unwrap();
    wr.verify().unwrap();
    let dupfd = rd.export().unwrap();
    dupfd.verify().unwrap();
    let s = format!("{}", dupfd.as_raw());
    assert_ok(&["--newdirfd", &s, "old", "new"], |cfg| {
        assert_eq!(
            cfg.newdirfd.as_ref().map(|d| d.as_raw()),
            Some(dupfd.as_raw())
        );
    });
}

#[test]
fn flags_empty_path() {
    assert_ok(&["--flags", "AT_EMPTY_PATH", "old", "new"], |cfg| {
        assert_eq!(cfg.flags, sys::fcntl::AT_EMPTY_PATH);
    });
}

#[test]
fn flags_symlink_nofollow() {
    assert_ok(&["--flags", "AT_SYMLINK_NOFOLLOW", "old", "new"], |cfg| {
        assert_eq!(cfg.flags, sys::fileat::AT_SYMLINK_NOFOLLOW);
    });
}

#[test]
fn flags_fold() {
    assert_ok(
        &["--flags", "AT_EMPTY_PATH|AT_SYMLINK_NOFOLLOW", "old", "new"],
        |cfg| {
            assert_eq!(
                cfg.flags,
                sys::fcntl::AT_EMPTY_PATH | sys::fileat::AT_SYMLINK_NOFOLLOW
            );
        },
    );
}

#[test]
fn flags_hex() {
    assert_ok(&["--flags", "0x1000", "old", "new"], |cfg| {
        assert_eq!(cfg.flags, sys::fcntl::AT_EMPTY_PATH);
    });
    assert_ok(&["--flags", "0x100", "old", "new"], |cfg| {
        assert_eq!(cfg.flags, sys::fileat::AT_SYMLINK_NOFOLLOW);
    });
}

#[test]
fn flags_unknown() {
    assert_invalid_arg(&["--flags", "AT_NOPE", "old", "new"])
}

#[test]
fn eq_syntax() {
    assert_ok(&["--flags=AT_SYMLINK_NOFOLLOW", "old", "new"], |cfg| {
        assert_eq!(cfg.flags, sys::fileat::AT_SYMLINK_NOFOLLOW);
    });
}

// --- exec (filesystem) ------------------------------------------------------

/// The `SyscallError`'s errno, wherever it sits in the report's chain.
fn errno_of(e: &Report<BuiltinError>) -> i32 {
    let se = e
        .downcast_ref::<sys::SyscallError>()
        .unwrap_or_else(|| panic!("no SyscallError in chain: {e}"));
    se.errno()
}

const EEXIST: i32 = 17;
const ENOENT: i32 = 2;

/// A directory fd for `path`, exported to a number the parse can consume.
fn dirfd_num(path: &std::path::Path) -> String {
    let c = CString::new(path.to_str().unwrap()).unwrap();
    let fd = sys::openat2::openat2(
        sys::AtFd::cwd(),
        c.as_c_str(),
        &sys::openat2::OpenHow::new(sys::fcntl::O_DIRECTORY as u64, 0),
    )
    .unwrap();
    format!("{}", fd.export().unwrap().as_raw())
}

/// Runs `linkat` on `args`; panics on parse error.
fn run_exec(args: &[&str]) -> Result<(), Report<BuiltinError>> {
    let owned: Vec<CString> = args.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    let cfg = builtins::linkat::parse::linkat_parse(&refs, false).unwrap();
    builtins::linkat::linkat_exec(&cfg)
}

#[test]
fn exec_publishes_tmpfile_into_newdirfd_only() {
    let root = scratch("linkat-publish");
    let sub = root.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    // Open an unlinked O_TMPFILE in `sub` and write to it.
    let subdirfd = sys::openat2::openat2(
        sys::AtFd::cwd(),
        CString::new(sub.to_str().unwrap()).unwrap().as_c_str(),
        &sys::openat2::OpenHow::new(sys::fcntl::O_DIRECTORY as u64, 0),
    )
    .unwrap();
    let tmp = sys::openat2::openat2(
        subdirfd.at(),
        c".",
        &sys::openat2::OpenHow::new((sys::fcntl::O_RDWR | sys::fcntl::O_TMPFILE) as u64, 0o600),
    )
    .unwrap();
    tmp.write_all(b"hello").unwrap();
    let tmpnum = tmp.export().unwrap().as_raw().to_string();
    let subnum = dirfd_num(&sub);

    run_exec(&[
        "--olddirfd",
        &tmpnum,
        "--newdirfd",
        &subnum,
        "--flags",
        "AT_EMPTY_PATH",
        "",
        "out",
    ])
    .unwrap();

    assert_eq!(std::fs::read(sub.join("out")).unwrap(), b"hello");
    assert!(
        std::fs::metadata(root.join("out")).is_err(),
        "root out must not exist"
    );
    drop(tmp);
    drop(subdirfd);
}

#[test]
fn exec_existing_target_is_eexist() {
    let dir = scratch("linkat");
    let src = dir.join("src");
    std::fs::write(&src, "x").unwrap();
    let dest = dir.join("dest");
    std::fs::write(&dest, "y").unwrap();
    let e = run_exec(&[src.to_str().unwrap(), dest.to_str().unwrap()]).unwrap_err();
    assert_eq!(errno_of(&e), EEXIST);
}

#[test]
fn exec_missing_parent_is_enoent() {
    let dir = scratch("linkat");
    let src = dir.join("src");
    std::fs::write(&src, "x").unwrap();
    let missing = dir.join("nope").join("dest");
    let e = run_exec(&[src.to_str().unwrap(), missing.to_str().unwrap()]).unwrap_err();
    assert_eq!(errno_of(&e), ENOENT);
}

/// `AT_EMPTY_PATH` with a non-empty `oldpath` is not the publish form: no
/// re-open happens, and the kernel resolves `oldpath` against
/// `--olddirfd` as usual (re-opening the directory fd as `O_PATH` and
/// passing it as the dirfd would fail `ENOTDIR`).
#[test]
fn exec_empty_path_with_named_oldpath_uses_oldpath() {
    let dir = scratch("linkat");
    std::fs::write(dir.join("src"), "x").unwrap();
    let d = dirfd_num(&dir);
    run_exec(&[
        "--olddirfd",
        &d,
        "--newdirfd",
        &d,
        "--flags",
        "AT_EMPTY_PATH",
        "src",
        "dest",
    ])
    .unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("dest")).unwrap(), "x");
}

/// `AT_EMPTY_PATH` with an empty `oldpath` but no `--olddirfd` has no fd
/// to re-open: the call falls through to `linkat(AT_FDCWD, …)` and fails.
#[test]
fn exec_empty_path_without_olddirfd_fails() {
    let e = run_exec(&["--flags", "AT_EMPTY_PATH", "", "out"]).unwrap_err();
    assert!(matches!(e.current_context(), BuiltinError::Syscall));
}

// --- strict (capability) mode ------------------------------------------------

fn with_dirfd<R, F: FnOnce(&str) -> R>(f: F) -> R {
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    rd.verify().unwrap();
    let s = rd.export().unwrap().as_raw().to_string();
    f(&s)
}

fn strict_linkat_parse(args: &[&str], f: impl FnOnce(&BuiltinError)) {
    let owned: Vec<CString> = args.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    match builtins::linkat::parse::linkat_parse(&refs, true) {
        Err(e) => f(e.current_context()),
        _ => panic!("expected Err"),
    }
}

#[test]
fn strict_bans_missing_olddirfd() {
    strict_linkat_parse(&["--newdirfd=AT_FDCWD", "old", "new"], |e| {
        assert!(matches!(e, BuiltinError::StrictRequiresDirfd));
    });
}

#[test]
fn strict_bans_missing_newdirfd() {
    with_dirfd(|d| {
        strict_linkat_parse(&["--olddirfd", d, "old", "new"], |e| {
            assert!(matches!(e, BuiltinError::StrictRequiresDirfd));
        });
    });
}

#[test]
fn strict_bans_absolute_oldpath() {
    with_dirfd(|d| {
        strict_linkat_parse(&["--olddirfd", d, "--newdirfd", d, "/absold", "new"], |e| {
            assert!(matches!(e, BuiltinError::StrictAbsolutePath));
        });
    });
}

#[test]
fn strict_bans_absolute_newpath() {
    with_dirfd(|d| {
        strict_linkat_parse(&["--olddirfd", d, "--newdirfd", d, "old", "/absnew"], |e| {
            assert!(matches!(e, BuiltinError::StrictAbsolutePath));
        });
    });
}

#[test]
fn strict_allows_both_dirfd_empty_oldpath() {
    with_dirfd(|d| {
        with_args(
            &[
                "--olddirfd",
                d,
                "--newdirfd",
                d,
                "--flags",
                "AT_EMPTY_PATH",
                "",
                "new",
            ],
            |a| {
                let cfg = builtins::linkat::parse::linkat_parse(a, true).unwrap();
                assert!(cfg.olddirfd.is_some());
                assert!(cfg.newdirfd.is_some());
                assert_eq!(cfg.oldpath.to_bytes(), b"");
            },
        );
    });
}

#[test]
fn non_strict_allows_no_dirfd_absolute() {
    with_args(&["/absold", "/absnew"], |a| {
        let cfg = builtins::linkat::parse::linkat_parse(a, false).unwrap();
        assert!(cfg.olddirfd.is_none());
        assert!(cfg.newdirfd.is_none());
        assert_eq!(cfg.oldpath.to_bytes(), b"/absold");
    });
}
