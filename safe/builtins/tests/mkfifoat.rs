#![cfg_attr(test, allow(clippy::unwrap_used))]

use builtins::error::BuiltinError;
use core::ffi::CStr;
use std::ffi::CString;
use sys::shellfd::TAG_MAX;
use testutil::scratch;

fn with_args<F: FnOnce(&[&CStr])>(strings: &[&str], f: F) {
    let owned: Vec<CString> = strings.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    f(&refs);
}

fn assert_err(args: &[&str], expected: BuiltinError) {
    with_args(args, |a| {
        match builtins::mkfifoat::parse::mkfifoat_parse(a, false) {
            Err(e) => {
                let ctx = e.current_context();
                match (ctx, expected) {
                    (BuiltinError::Help, BuiltinError::Help) => {}
                    (BuiltinError::InvalidArgument(_), BuiltinError::InvalidArgument(_)) => {}
                    (BuiltinError::ModeReopenDenied, BuiltinError::ModeReopenDenied) => {}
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

fn assert_invalid_arg_msg(args: &[&str], expected: &str) {
    with_args(args, |a| {
        let Err(e) = builtins::mkfifoat::parse::mkfifoat_parse(a, false) else {
            panic!("expected Err");
        };
        assert!(
            matches!(e.current_context(), BuiltinError::InvalidArgument(msg) if *msg == expected),
            "expected InvalidArgument({expected:?}), got {}",
            e.current_context()
        );
    });
}

fn assert_ok<F: FnOnce(&builtins::mkfifoat::parse::MkfifoatConfig)>(args: &[&str], f: F) {
    with_args(args, |a| {
        match builtins::mkfifoat::parse::mkfifoat_parse(a, false) {
            Ok(cfg) => f(&cfg),
            Err(e) => panic!("expected Ok, got Err({e})"),
        }
    });
}

#[test]
fn basic() {
    assert_ok(&["--mode", "600", "pipe"], |cfg| {
        assert!(cfg.dirfd.is_none());
        assert_eq!(cfg.mode, 0o600);
        assert_eq!(cfg.path.to_bytes(), b"pipe");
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
    assert_invalid_arg(&["--bad", "x"])
}

#[test]
fn short_flag_no_path() {
    assert_invalid_arg(&["-x"])
}

#[test]
fn missing_path() {
    assert_invalid_arg(&["--mode", "600"])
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
    assert_invalid_arg(&["--mode"])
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
fn mode_octal() {
    assert_ok(&["--mode", "600", "x"], |cfg| {
        assert_eq!(cfg.mode, 0o600);
    });
}

#[test]
fn mode_hex() {
    assert_ok(&["--mode", "0x180", "x"], |cfg| {
        assert_eq!(cfg.mode, 0o600);
    });
}

#[test]
fn mode_octal_prefix() {
    assert_ok(&["--mode", "0o600", "x"], |cfg| {
        assert_eq!(cfg.mode, 0o600);
    });
}

#[test]
fn mode_overflow() {
    assert_invalid_arg(&["--mode", "0x100000000", "x"])
}

/// A mode-less invocation gets `mkfifo(1)`'s default, so the `O_RDWR` reopen
/// of the new FIFO succeeds (the reported mode-0 trap).
#[test]
fn mode_default_is_the_create_mode() {
    assert_ok(&["pipe"], |cfg| {
        assert_eq!(cfg.mode, builtins::mode::CREATE_MODE);
    });
}

#[test]
fn mode_boundary_owner_read_write_is_accepted() {
    assert_ok(&["--mode", "600", "x"], |cfg| {
        assert_eq!(cfg.mode, 0o600);
    });
    assert_ok(&["--mode", "666", "x"], |cfg| {
        assert_eq!(cfg.mode, 0o666);
    });
}

/// The unit-test cache holds the umask at 0, so these are pure bit checks: a
/// mode without the owner `w` (or `r`) bit is refused before `mkfifoat` runs.
#[test]
fn mode_without_owner_read_write_is_denied() {
    assert_err(&["--mode", "500", "x"], BuiltinError::ModeReopenDenied);
    assert_err(&["--mode", "200", "x"], BuiltinError::ModeReopenDenied);
    assert_err(&["--mode", "400", "x"], BuiltinError::ModeReopenDenied);
    assert_err(&["--mode", "077", "x"], BuiltinError::ModeReopenDenied);
}

#[test]
fn explicit_mode_zero_is_denied() {
    assert_err(&["--mode", "0", "x"], BuiltinError::ModeReopenDenied);
}

#[test]
fn resolve_single() {
    assert_ok(&["--resolve", "RESOLVE_BENEATH", "x"], |cfg| {
        assert_eq!(cfg.resolve, 8);
    });
}

#[test]
fn resolve_or() {
    assert_ok(
        &["--resolve", "RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS", "x"],
        |cfg| {
            // BENEATH (8) | NO_SYMLINKS (4) — the uapi bit values, not the
            // name order (task #229).
            assert_eq!(cfg.resolve, 12);
        },
    );
}

#[test]
fn resolve_no_magiclinks() {
    assert_ok(&["--resolve", "RESOLVE_NO_MAGICLINKS", "x"], |cfg| {
        assert_eq!(cfg.resolve, 2);
    });
}

#[test]
fn resolve_no_xdev() {
    assert_ok(&["--resolve", "RESOLVE_NO_XDEV", "x"], |cfg| {
        // NO_XDEV is bit 0 in the uapi header (task #229).
        assert_eq!(cfg.resolve, 1);
    });
}

#[test]
fn resolve_cached() {
    assert_ok(&["--resolve", "RESOLVE_CACHED", "x"], |cfg| {
        assert_eq!(cfg.resolve, 32);
    });
}

#[test]
fn resolve_hex() {
    assert_ok(&["--resolve", "0xff", "x"], |cfg| {
        assert_eq!(cfg.resolve, 255);
    });
}

#[test]
fn eq_syntax() {
    assert_ok(&["--mode=600", "x"], |cfg| {
        assert_eq!(cfg.mode, 0o600);
    });
}

/// Runs `mkfifoat_exec` on `args` and returns the received handle, asserting
/// the capture tag.
fn run_exec(args: &[&CStr], expected_tag: &[u8]) -> sys::LocalFd {
    let (shell_a, shell_b) = sys::net::socketpair().unwrap();
    shell_a.verify().unwrap();
    shell_b.verify().unwrap();
    let receiver = shell_b;
    sys::shellfd::set_capture_active(true);

    shell_a.export().unwrap();
    let shell_sock = shell_a.try_clone().unwrap();
    drop(shell_a);

    let cfg = builtins::mkfifoat::parse::mkfifoat_parse(args, false).unwrap();
    builtins::mkfifoat::mkfifoat_exec(&cfg, &shell_sock).unwrap();

    let mut buf = [0u8; TAG_MAX];
    let (fd, tag) = receiver
        .recv_fd(&mut buf, sys::Pid::from_raw(std::process::id() as i32))
        .unwrap();
    fd.verify().unwrap();
    assert_eq!(tag.to_bytes(), expected_tag);
    drop(receiver);
    fd
}

/// `mkfifoat` without `--dirfd` resolves against the CWD (the `AtFd::cwd()`
/// arm) and sends a handle tagged `fifo` that is the created FIFO.
#[test]
fn mkfifoat_exec_sends_fifo_handle() {
    let dir = scratch("mkfifoat");
    let path = dir.join("pipe");
    let cpath = CString::new(path.to_str().unwrap()).unwrap();

    let mode_arg = CString::from(c"--mode");
    let mode_val = CString::from(c"600");
    let args = [mode_arg.as_c_str(), mode_val.as_c_str(), cpath.as_c_str()];
    let fd = run_exec(&args, b"fifo");

    let st = fd.fstat().unwrap();
    assert_eq!(
        st.mode & sys::stat::S_IFMT,
        sys::stat::S_IFIFO,
        "expected fifo"
    );

    // The handle must point at the same object as the path on disk.
    let st2 = sys::stat::stat(&cpath).unwrap();
    assert_eq!(st.ino, st2.ino);
    assert_eq!(st.dev, st2.dev);

    drop(fd);
}

/// Regression for the mode-0 trap: `mkfifoat` with no `--mode` must create the
/// FIFO *and* hand back the handle (it used to fail `EACCES` on its own reopen
/// and leave the FIFO on disk with no fd).
#[test]
fn mkfifoat_exec_without_mode() {
    let dir = scratch("mkfifoat");
    let cpath = CString::new(dir.join("pipe").to_str().unwrap()).unwrap();

    let fd = run_exec(&[cpath.as_c_str()], b"fifo");

    let st = fd.fstat().unwrap();
    assert_eq!(
        st.mode & sys::stat::S_IFMT,
        sys::stat::S_IFIFO,
        "expected fifo"
    );
    // The default carries the owner `w` bit under every normal umask
    // (`0666 & ~umask`), which is what makes the `O_RDWR` reopen work.
    assert_eq!(st.mode & 0o200, 0o200, "owner must keep the w bit");

    drop(fd);
}

/// With `--dirfd`, the FIFO is created inside the given directory (the
/// `ImportedFd::at` arm).
#[test]
fn mkfifoat_exec_with_dirfd() {
    let dir = scratch("mkfifoat");
    let cdir = CString::new(dir.to_str().unwrap()).unwrap();
    // O_DIRECTORY (O_RDONLY is 0) so the handle is a directory fd.
    let dir_local = sys::openat2::open(&cdir, sys::fcntl::O_DIRECTORY).unwrap();
    // `--dirfd` takes a borrowed (CLOEXEC-clear) fd number.
    let dir_fd = dir_local.export().unwrap();

    let dirfd_arg = CString::from(c"--dirfd");
    let dirfd_val = CString::new(dir_fd.as_raw().to_string()).unwrap();
    let mode_arg = CString::from(c"--mode");
    let mode_val = CString::from(c"600");
    let name = CString::from(c"pipe");
    let args = [
        dirfd_arg.as_c_str(),
        dirfd_val.as_c_str(),
        mode_arg.as_c_str(),
        mode_val.as_c_str(),
        name.as_c_str(),
    ];
    let fd = run_exec(&args, b"fifo");

    let st = fd.fstat().unwrap();
    assert_eq!(
        st.mode & sys::stat::S_IFMT,
        sys::stat::S_IFIFO,
        "expected fifo"
    );

    let cpath = CString::new(dir.join("pipe").to_str().unwrap()).unwrap();
    let st2 = sys::stat::stat(&cpath).unwrap();
    assert_eq!(st.ino, st2.ino);
    assert_eq!(st.dev, st2.dev);

    drop(fd);
    // `dir_fd` is a non-owning export (like the mkdirat test's); its dup is
    // closed when the test process exits. Only the owning `dir_local` drops.
    drop(dir_local);
}

/// Special bits (setuid/setgid/sticky) are stripped: only `mode & 0o777` is
/// passed to `mkfifoat`. 0o600 keeps its value under any umask, so the
/// equality holds in any environment.
#[test]
fn mkfifoat_exec_masks_special_bits() {
    let dir = scratch("mkfifoat");
    let cpath = CString::new(dir.join("pipe").to_str().unwrap()).unwrap();

    let mode_arg = CString::from(c"--mode");
    let mode_val = CString::from(c"0o1600");
    let args = [mode_arg.as_c_str(), mode_val.as_c_str(), cpath.as_c_str()];
    let fd = run_exec(&args, b"fifo");

    let st = fd.fstat().unwrap();
    assert_eq!(st.mode & 0o7777, 0o600, "special bits must be stripped");

    drop(fd);
}

// --- `--resolve` on the reopen ------------------------------------------------

/// The errno of `mkfifoat_exec`'s failure — the shape `tests/unlinkat.rs`
/// carries, duplicated locally (moving it into `testutil` would be a source
/// change with its own mutants map for no gain).
fn exec_errno(args: &[&str]) -> i32 {
    let owned: Vec<CString> = args.iter().map(|s| CString::new(*s).unwrap()).collect();
    let refs: Vec<&CStr> = owned.iter().map(|cs| cs.as_c_str()).collect();
    let cfg = builtins::mkfifoat::parse::mkfifoat_parse(&refs, false).unwrap();

    let (shell_a, shell_b) = sys::net::socketpair().unwrap();
    shell_a.verify().unwrap();
    shell_b.verify().unwrap();
    sys::shellfd::set_capture_active(true);
    shell_a.export().unwrap();
    let shell_sock = shell_a.try_clone().unwrap();
    drop(shell_a);

    match builtins::mkfifoat::mkfifoat_exec(&cfg, &shell_sock) {
        Err(e) => e
            .downcast_ref::<sys::SyscallError>()
            .unwrap_or_else(|| panic!("no SyscallError in chain: {e}"))
            .errno(),
        Ok(()) => {
            let mut tag = [0u8; TAG_MAX];
            match shell_b.recv_fd(&mut tag, sys::Pid::from_raw(std::process::id() as i32)) {
                Ok(_) => panic!("expected Err, the builtin succeeded"),
                Err(e) => panic!("expected Err, the builtin succeeded: {e}"),
            }
        }
    }
}

/// `--resolve` reaches the *reopen* of a created FIFO: `s_dir` → `sub` is a
/// directory symlink, so `mkfifoat --resolve RESOLVE_NO_SYMLINKS s_dir/p`
/// creates `sub/p` (mkfifoat itself resolves symlinks) and its `O_RDWR` reopen
/// walks the symlink and fails `ELOOP` — the wiring `mkfifoat.rs`'s
/// `resolve: cfg.resolve` carries. The control (`plain`, no symlink component)
/// reopens fine (task #735).
#[test]
fn resolve_no_symlinks_applies_to_the_reopen_of_a_created_fifo() {
    let dir = scratch("mkfifoat");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::os::unix::fs::symlink("sub", dir.join("s_dir")).unwrap();

    let path = dir.join("s_dir").join("p");
    let args = ["--resolve", "RESOLVE_NO_SYMLINKS", path.to_str().unwrap()];
    assert_eq!(exec_errno(&args), sys::errno::ELOOP);

    let plain = CString::new(dir.join("plainfifo").to_str().unwrap()).unwrap();
    let fd = run_exec(&[plain.as_c_str()], b"fifo");
    drop(fd);
}

// --- strict (capability) mode ------------------------------------------------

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
        match builtins::mkfifoat::parse::mkfifoat_parse(a, true) {
            Err(e) => f(e.current_context()),
            _ => panic!("expected Err"),
        }
    });
}

#[test]
fn strict_bans_missing_dirfd() {
    strict_parse(&["pipe"], |e| {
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

#[test]
fn strict_allows_explicit_dirfd_relative() {
    with_dirfd(|d| {
        with_args(&["--dirfd", d, "--mode", "600", "pipe"], |a| {
            let cfg = builtins::mkfifoat::parse::mkfifoat_parse(a, true).unwrap();
            assert!(cfg.dirfd.is_some());
        });
    });
}

/// Strict bans an implicit permission: a create with an explicit `--dirfd` but
/// no `--mode` is refused (the mode ban, not the dirfd ban, fires).
#[test]
fn strict_requires_explicit_mode() {
    with_dirfd(|d| {
        strict_parse(&["--dirfd", d, "pipe"], |e| {
            assert!(matches!(e, BuiltinError::StrictRequiresMode));
        });
    });
}

#[test]
fn non_strict_allows_missing_dirfd_absolute() {
    with_args(&["/abs"], |a| {
        let cfg = builtins::mkfifoat::parse::mkfifoat_parse(a, false).unwrap();
        assert!(cfg.dirfd.is_none());
    });
}

#[test]
fn missing_dirfd_value_reports_arg() {
    assert_invalid_arg_msg(&["--dirfd"], "arg");
}

#[test]
fn missing_mode_value_reports_arg() {
    assert_invalid_arg_msg(&["--mode"], "arg");
}

#[test]
fn missing_resolve_value_reports_arg() {
    assert_invalid_arg_msg(&["--resolve"], "arg");
}

#[test]
fn bad_mode_reports_mode() {
    assert_invalid_arg_msg(&["--mode", "9", "x"], "mode");
}

#[test]
fn bad_resolve_reports_resolve() {
    assert_invalid_arg_msg(&["--resolve", "bogus", "x"], "resolve");
}

#[test]
fn missing_path_reports_path() {
    assert_invalid_arg_msg(&["--mode", "600"], "path");
}

#[test]
fn empty_path_reports_path() {
    assert_invalid_arg_msg(&[""], "path");
}

#[test]
fn default_resolve_is_zero() {
    assert_ok(&["--mode", "600", "x"], |cfg| {
        assert_eq!(cfg.resolve, 0);
    });
}
