#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::format;
use alloc::string::{String, ToString};
use std::os::unix::fs::{MetadataExt, PermissionsExt};

use sys::ImportedStr;
use sys::LocalFd;
use sys::ShortCStr;
use sys::fcntl::O_DIRECTORY;
use sys::fcntl::O_PATH;

use crate::error::child_process::ChildProcessError;
use crate::exec::search::path::entry;
use crate::exec::search::{open_checked, search_path};
use crate::exec::{resolve_path, resolve_path_str, resolve_std_path};
use crate::state::{HashPin, ShellState};
use testutil::Scratch;

/// A scratch dir holding an executable `mybin`. The search's directory list is
/// read from the shell's variable table (task #738), so the unit rows that care
/// set `PATH` on the state ([`state`]) and the rest take the built-in default;
/// the safe crates forbid the `unsafe` `std::env::set_var`, so the integration
/// rows in `tests/strict.rs` set the startup environment instead.
fn scratch() -> Scratch {
    let guard = testutil::scratch("search");
    let helper = guard.join("mybin");
    std::fs::write(&helper, b"#!/bin/sh\necho SEARCH-OK\n").unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
    guard
}

fn cstr(path: &str) -> CString {
    CString::new(path).unwrap()
}

fn dir_fd(dir: &std::path::Path) -> LocalFd {
    sys::openat2::open(cstr(&dir.to_string_lossy()), O_DIRECTORY).unwrap()
}

/// An existing absolute pathname of a regular file, for the non-strict arms.
fn manifest_file() -> String {
    format!("{}/Cargo.toml", env!("CARGO_MANIFEST_DIR"))
}

fn word(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

/// A fresh shell state with the inherited environment cleared: the search reads
/// `PATH` through the variable table, so a test that does not set it gets the
/// built-in default list instead of the harness's own `PATH`.
fn state() -> ShellState {
    let mut state = ShellState::new();
    state.environ.clear();
    state
}

/// The same, with `strict` on.
fn strict_state() -> ShellState {
    let mut state = state();
    state.options |= crate::options::STRICT;
    state
}

/// Strict bans an absolute program word containing `/`.
#[test]
fn strict_bans_absolute_program_word() {
    let err = resolve_path_str(&word("/bin/sh"), &strict_state())
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
    // The same word resolves untouched when strict is off.
    let name = resolve_path_str(&word("/bin/sh"), &state()).unwrap();
    assert_eq!(name.as_bytes().unwrap(), b"/bin/sh");
}

/// Strict bans an absolute pinned path *before* the PATH search, so a strict
/// run never resolves a pinned program from the filesystem root.
#[test]
fn strict_bans_absolute_pin() {
    let mut state = strict_state();
    state
        .hash_table
        .insert(word("prog"), HashPin::name_only(word("/bin/sh")));
    let err = resolve_path_str(&word("prog"), &state).err().unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
}

/// Strict bans an absolute PATH entry (the ban rides inside the search loop,
/// naming the entry); the entry name is what the error carries.
#[test]
fn strict_bans_absolute_path_entry() {
    let err = search_path(&word("/usr/bin/ls"), &strict_state())
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
}

/// A relative lookup under strict resolves against the base fd, and the
/// returned pin is the joined relative pathname (a `.` entry contributes no
/// `./` prefix — that string is what `hash` pins and `type` prints).
#[test]
fn strict_relative_join_needs_no_dot_prefix() {
    let dir = scratch();
    let mut state = strict_state();
    state.insert_cwd(dir_fd(&dir));
    state
        .hash_table
        .insert(word("prog"), HashPin::name_only(word("mybin")));
    let name = resolve_path_str(&word("prog"), &state).unwrap();
    assert_eq!(name.as_bytes().unwrap(), b"mybin");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::copy(dir.join("mybin"), dir.join("sub").join("mybin")).unwrap();
    let mut state = strict_state();
    state.insert_cwd(dir_fd(&dir));
    state
        .hash_table
        .insert(word("prog"), HashPin::name_only(word("sub/mybin")));
    let name = resolve_path_str(&word("prog"), &state).unwrap();
    assert_eq!(name.as_bytes().unwrap(), b"sub/mybin");
}

/// The strict base: a relative pathname opens through the pinned dirfd; with
/// no `%CWD` fd (defensive) it falls back to the process CWD.
#[test]
fn strict_base_falls_back_to_process_cwd() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let base = dir_fd(&dir);
    assert!(open_checked(&word("Cargo.toml"), true, Some(&base)).is_ok());
    assert!(open_checked(&word("Cargo.toml"), true, None).is_ok());
}

/// The strict open carries `RESOLVE_NO_SYMLINKS`: a symlinked pathname is the
/// violation (`ELOOP` → `StrictSymlink`), and the non-strict open carries no
/// resolve flag and follows the link (task #229).
#[test]
fn strict_open_rejects_a_symlinked_pathname() {
    let dir = scratch();
    std::os::unix::fs::symlink("mybin", dir.join("link")).unwrap();
    let base = dir_fd(&dir);
    let err = open_checked(&word("link"), true, Some(&base))
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictSymlink(_)
    ));
    // The non-strict open follows the link (an absolute pathname resolves the
    // same from any process CWD).
    let abs = format!("{}/link", dir.to_str().unwrap());
    assert!(open_checked(&word(&abs), false, None).is_ok());
}

/// Strict bans an absolute pathname at the open site too; non-strict opens it
/// verbatim (the pre-strict behavior, byte-for-byte).
#[test]
fn open_checked_bans_absolute_only_under_strict() {
    let abs = word(&manifest_file());
    let err = open_checked(&abs, true, None).err().unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
    assert!(open_checked(&abs, false, None).is_ok());
}

/// Non-strict `resolve_path` opens the resolved path (the ban is inert).
#[test]
fn non_strict_resolve_path_opens_absolute() {
    let abs = word(&manifest_file());
    let fd = resolve_path(&abs, &state());
    assert!(fd.is_ok());
    let err = resolve_path(&abs, &strict_state()).err().unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
}

/// A pin that no longer opens falls back to the PATH search (self-heal), which
/// reports `NotFound` for a name the search cannot resolve.
#[test]
fn stale_pin_falls_back_to_path_search() {
    let mut state = state();
    state.hash_table.insert(
        word("fdshell-absent-task136"),
        HashPin::name_only(word("/nonexistent-fdshell-task136/x")),
    );
    let err = resolve_path_str(&word("fdshell-absent-task136"), &state)
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::NotFound(_)
    ));
}

/// An empty name is never "found" through a directory entry (`dir/` opens).
#[test]
fn empty_name_is_not_found() {
    let err = search_path(&ShortCStr::new(), &state()).err().unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::NotFound(_)
    ));
    let err = search_path(&ShortCStr::new(), &strict_state())
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::NotFound(_)
    ));
}

/// Non-strict resolves a relative program path against the process CWD, in a
/// forked child so only the child's CWD moves (LESSONS: test children exit
/// with `sys::exit`, and a forked harness swallows the child's panics unless
/// caught). Strict mode has no process-CWD route: the same word opens through
/// the pinned base fd, from any CWD.
#[test]
fn relative_program_path_follows_the_process_cwd() {
    let dir = scratch();
    let dir = dir.to_string_lossy().to_string();
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            let check = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                sys::openat2::open(cstr(&dir), O_DIRECTORY)
                    .unwrap()
                    .fchdir()
                    .unwrap();
                let rel = word("./mybin");
                assert_eq!(
                    resolve_path_str(&rel, &state())
                        .unwrap()
                        .as_bytes()
                        .unwrap(),
                    b"./mybin"
                );
                assert!(resolve_path(&rel, &state()).is_ok());
                // The same relative form opens through a base fd when strict.
                let base = dir_fd(std::path::Path::new(&dir));
                assert!(open_checked(&rel, true, Some(&base)).is_ok());
            }));
            sys::exit(i32::from(check.is_err()));
        }
        Some(pidfd) => {
            let status = pidfd.wait_pidfd().unwrap();
            assert_eq!(
                status.exit_code(),
                0,
                "child failed, exit={}",
                status.exit_code()
            );
        }
    }
}

/// The pinned `%CWD` fd is strict mode's resolution base; `ShellState::new()`
/// has none (startup seeds it), and `strict` is off by default.
#[test]
fn shell_state_exposes_the_strict_base() {
    use crate::state::ShellState;
    let state = ShellState::new();
    assert!(state.cwd_fd().is_none());
    assert!(!state.strict());
    let dir = scratch();
    let mut state = ShellState::new();
    state.insert_cwd(dir_fd(&dir));
    assert!(state.cwd_fd().is_some());
    state.options |= crate::options::STRICT;
    assert!(state.strict());
}

/// The strict base is a `LocalFd` borrowed as an `AtFd` view, and the path
/// argument rides as an exported (NUL-terminated) string.
#[test]
fn base_fd_opens_the_target_through_openat2() {
    let dir = scratch();
    let base = dir_fd(&dir);
    let name = word("mybin").export();
    let fd = sys::openat2::openat2(
        sys::AtFd::from(&base),
        &name,
        &sys::openat2::OpenHow::new(O_PATH as u64, 0),
    );
    assert!(fd.is_ok());
}

/// The default-path search (task #704): a bare name is looked up in
/// `confstr(_CS_PATH)` — the host's default path holds `sh`, and a name no entry
/// holds is `NotFound`, not a `PATH` answer.
#[test]
fn std_path_searches_the_default_path() {
    assert!(resolve_std_path(&word("sh"), false, None).is_ok());
    let err = resolve_std_path(&word("fdshell-absent-task704"), false, None)
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::NotFound(_)
    ));
    // An empty name is no file in any list.
    let err = resolve_std_path(&ShortCStr::new(), false, None)
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::NotFound(_)
    ));
}

/// A word carrying `/` **is** the program: it opens through the same checked
/// open, and strict bans it as an absolute program word.
#[test]
fn std_path_slash_name_is_the_program_itself() {
    let abs = word(&manifest_file());
    assert!(resolve_std_path(&abs, false, None).is_ok());
    let err = resolve_std_path(&abs, true, None).err().unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
}

/// Strict bans the default path's absolute entries the moment the loop reaches
/// them, exactly as it bans an absolute `PATH` entry.
#[test]
fn std_path_strict_bans_absolute_entries() {
    let err = resolve_std_path(&word("sh"), true, None).err().unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
}

/// A `:`-separated empty `PATH` entry is `.` in both modes — POSIX's
/// zero-length prefix names the current working directory, and bash treats it
/// so (task #230); any other entry passes through unchanged.
#[test]
fn empty_path_entry_is_the_working_dir() {
    let dot = entry(word("")).as_bytes().unwrap().to_vec();
    assert_eq!(dot, b".".to_vec());
    let bin = entry(word("bin")).as_bytes().unwrap().to_vec();
    assert_eq!(bin, b"bin".to_vec());
}

/// An in-script `PATH` assignment reaches the search: the value lands in the
/// variable table and the lookup reads it there, so the entry is the one the
/// script set (task #738 — bash runs the program, `getenv` did not).
#[test]
fn assigned_path_value_reaches_the_search() {
    let dir = scratch();
    let dir = dir.to_string_lossy().to_string();
    let mut state = state();
    state.set_var(c"PATH".into(), ImportedStr::shell(word(&dir)));
    let name = resolve_path_str(&word("mybin"), &state).unwrap();
    assert_eq!(name.as_bytes().unwrap(), format!("{dir}/mybin").as_bytes());
}

/// The PATH-search arm returns the winning open itself: `resolve_path`
/// for a bare name found through `$PATH` yields a live fd (task #847 — no
/// second resolution of the returned name).
#[test]
fn resolve_path_via_path_search_returns_live_fd() {
    let dir = scratch();
    let dir = dir.to_string_lossy().to_string();
    let mut state = state();
    state.set_var(c"PATH".into(), ImportedStr::shell(word(&dir)));
    let fd = resolve_path(&word("mybin"), &state).unwrap();
    fd.verify().unwrap();
}

/// An **empty** `PATH` value searches the working directory only — POSIX leaves
/// the empty list implementation-defined, bash searches `.` (task #738). The
/// forked child moves the process CWD, so the `.` entry is the scratch dir.
#[test]
fn empty_path_value_searches_the_working_dir() {
    let dir = scratch();
    let dir = dir.to_string_lossy().to_string();
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            let check = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                sys::openat2::open(cstr(&dir), O_DIRECTORY)
                    .unwrap()
                    .fchdir()
                    .unwrap();
                let mut state = state();
                state.set_var(c"PATH".into(), ImportedStr::shell(ShortCStr::new()));
                assert_eq!(
                    search_path(&word("mybin"), &state)
                        .unwrap()
                        .0
                        .as_bytes()
                        .unwrap(),
                    b"mybin"
                );
            }));
            sys::exit(i32::from(check.is_err()));
        }
        Some(pidfd) => {
            let status = pidfd.wait_pidfd().unwrap();
            assert_eq!(
                status.exit_code(),
                0,
                "child failed, exit={}",
                status.exit_code()
            );
        }
    }
}

/// Strict bans an absolute fd pin's stored path, on both the
/// `resolve_path_str` display arm and the exec arm (task #849).
#[test]
fn strict_bans_absolute_fd_pin() {
    let dir = scratch();
    let abs = format!("{}/mybin", dir.to_string_lossy());
    let fd = open_checked(&word(&abs), false, None).unwrap();
    let mut state = strict_state();
    state
        .hash_table
        .insert(word("mybin"), HashPin::validated(word(&abs), fd));
    let err = resolve_path_str(&word("mybin"), &state).err().unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
    let err = resolve_path(&word("mybin"), &state).err().unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictPath(_)
    ));
}

/// A symlink loop is `ELOOP` under both modes, but only strict calls it
/// a violation: the non-strict open stays `NotFound` (task #229's
/// `strict &&` gate, not the errno alone).
#[test]
fn non_strict_symlink_loop_is_not_found_not_a_strict_ban() {
    let dir = scratch();
    std::os::unix::fs::symlink("loop_b", dir.join("loop_a")).unwrap();
    std::os::unix::fs::symlink("loop_a", dir.join("loop_b")).unwrap();
    let err = open_checked(&word("loop_a"), false, Some(&dir_fd(&dir)))
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::NotFound(_)
    ));
    let err = open_checked(&word("loop_a"), true, Some(&dir_fd(&dir)))
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::StrictSymlink(_)
    ));
}

/// A validated pin execs the pinned inode even after the name is replaced
/// (task #849): the pin holds the fd, so `resolve_path` clones it instead
/// of re-resolving the name — the replacement's inode is never seen.
#[test]
fn validated_pin_execs_the_pinned_inode_after_replacement() {
    let dir = scratch();
    let abs = format!("{}/mybin", dir.to_string_lossy());
    let fd = open_checked(&word(&abs), false, None).unwrap();
    let original_ino = fd.fstat().unwrap().ino;
    let mut state = state();
    state
        .hash_table
        .insert(word("mybin"), HashPin::validated(word(&abs), fd));
    // Replace the file at the path with a new inode (rename-over).
    let replacement = dir.join("mybin.new");
    std::fs::write(&replacement, b"#!/bin/sh\necho REPLACED\n").unwrap();
    std::fs::rename(&replacement, dir.join("mybin")).unwrap();
    assert_ne!(
        std::fs::metadata(dir.join("mybin")).unwrap().ino(),
        original_ino,
        "the rename-over must have produced a new inode"
    );
    let resolved = resolve_path(&word("mybin"), &state).unwrap();
    assert_eq!(resolved.fstat().unwrap().ino, original_ino);
    // Display still reports the stored name, with no open.
    assert_eq!(
        resolve_path_str(&word("mybin"), &state)
            .unwrap()
            .as_bytes()
            .unwrap(),
        abs.as_bytes()
    );
}

/// A validated pin survives unlinking the name (task #849): the fd stays
/// valid where a name-only pin would fall back to the PATH search.
#[test]
fn validated_pin_survives_unlinking_the_name() {
    let dir = scratch();
    let abs = format!("{}/mybin", dir.to_string_lossy());
    let fd = open_checked(&word(&abs), false, None).unwrap();
    let mut state = state();
    state
        .hash_table
        .insert(word("mybin"), HashPin::validated(word(&abs), fd));
    std::fs::remove_file(dir.join("mybin")).unwrap();
    resolve_path(&word("mybin"), &state)
        .unwrap()
        .verify()
        .unwrap();
}

/// An absent `PATH` takes the built-in default list, not an empty one: a name
/// the default holds is found (`sh`, in `/bin`), a name it does not hold is
/// `NotFound` (task #738 — the unset fallback is unchanged).
#[test]
fn unset_path_falls_back_to_the_default_list() {
    let mut state = state();
    state.unset_var(&c"PATH".into());
    assert!(resolve_path_str(&word("sh"), &state).is_ok());
    let err = resolve_path_str(&word("fdshell-absent-task738"), &state)
        .err()
        .unwrap();
    assert!(matches!(
        err.current_context(),
        ChildProcessError::NotFound(_)
    ));
}
