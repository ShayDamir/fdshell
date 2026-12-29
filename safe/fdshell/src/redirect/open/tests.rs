#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use std::os::unix::fs::PermissionsExt;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::redirect::OpenRedirectError;
use crate::mask::MaskBit::Unquoted;
use crate::options::{FAILGLOB, NOCLOBBER, NOGLOB, NULLGLOB, STRICT};
use crate::redirect::{
    MIN_SHELL_FD, OpenedTarget, RedirectDef, RedirectDirection, RedirectSource, open_redirect_files,
};
use crate::state::ShellState;
use sys::fcntl::{O_DIRECTORY, O_RDONLY};
use sys::pipe::pipe2;
use testutil::Scratch;

/// A scratch dir with `a1 a2` (unit-test cwd is the repo root, so the pattern
/// below is absolute). The returned pair is the dir path plus its drop guard
/// — bind both (`let (dir, _scratch) = scratch();`).
fn scratch() -> (String, Scratch) {
    let guard = testutil::scratch("redir");
    for name in ["a1", "a2"] {
        std::fs::write(guard.join(name), b"").unwrap();
    }
    (String::from(guard.to_str().unwrap()), guard)
}

#[test]
fn multi_match_target_is_ambiguous_redirect() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    let path = ShortCStr::from_vec(format!("{dir}/a*").into_bytes()).unwrap();
    let def = RedirectDef {
        export_to: 1,
        extra_to: None,
        direction: RedirectDirection::Write,
        source: RedirectSource::path(path, Vec::new()),
    };
    let report = open_redirect_files(&[def], &cell).err().unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::AmbiguousRedirect { .. }
    ));
}

#[test]
fn single_match_target_opens_the_match() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    let path = ShortCStr::from_vec(format!("{dir}/a1").into_bytes()).unwrap();
    let def = RedirectDef {
        export_to: 1,
        extra_to: None,
        direction: RedirectDirection::Write,
        source: RedirectSource::path(path, Vec::new()),
    };
    let fds = open_redirect_files(&[def], &cell).unwrap();
    assert_eq!(fds.len(), 1);
    // The re-home lands exactly on the anti-clobber floor for a fd-1 def.
    let OpenedTarget::File { fd, .. } = fds.first().unwrap() else {
        panic!("a single match is a file entry");
    };
    assert_eq!(fd.as_ref().unwrap().as_raw(), MIN_SHELL_FD);
}

/// A cell with `%CWD` pinned to `dir` and the given options set: the launcher
/// here is the unit test, so strict mode's route (`redirect/open/strict.rs`)
/// runs in-process — integration tests spawn the binary, which the coverage
/// build does not instrument.
fn cell_with(dir: &str, options: u32) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    let fd = sys::openat2::open(CString::new(dir).unwrap().as_c_str(), O_DIRECTORY).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.insert_cwd(fd);
        state.options |= options;
    }
    cell
}

fn write_def(path: &str) -> RedirectDef {
    RedirectDef {
        export_to: 1,
        extra_to: None,
        direction: RedirectDirection::Write,
        source: RedirectSource::path(
            ShortCStr::from_vec(path.as_bytes().to_vec()).unwrap(),
            Vec::new(),
        ),
    }
}

fn read_def(path: &str) -> RedirectDef {
    RedirectDef {
        export_to: 0,
        extra_to: None,
        direction: RedirectDirection::Read,
        source: RedirectSource::path(
            ShortCStr::from_vec(path.as_bytes().to_vec()).unwrap(),
            Vec::new(),
        ),
    }
}

/// The `&>` family's def: fd 1 (`export_to`) and fd 2 (`extra_to`) share the
/// def's single open (task #251).
fn combined_def(path: &str) -> RedirectDef {
    RedirectDef {
        export_to: 1,
        extra_to: Some(2),
        direction: RedirectDirection::Write,
        source: RedirectSource::path(
            ShortCStr::from_vec(path.as_bytes().to_vec()).unwrap(),
            Vec::new(),
        ),
    }
}

/// The single-open pin: one `combined` def yields **one** opened fd, above
/// every target of the command **and** at or above the shell's fd floor, and the
/// path is opened exactly once (fd 2 is fed by a clone of that fd in `resolve`,
/// not by a second open). The def's highest target is fd 2, so the number here is
/// the floor's, not the anti-clobber minimum's: deleting the floor lands the open
/// at fd 3 and fails this pin.
#[test]
fn combined_def_opens_the_path_once() {
    let (dir, _scratch) = scratch();
    let abs = format!("{dir}/a1");
    let cell = ForkCell::new(ShellState::new());
    let fds = open_redirect_files(&[combined_def(&abs)], &cell).unwrap();
    assert_eq!(
        fds.len(),
        1,
        "one operator, one open: fd 2 is a clone, not a second open"
    );
    let OpenedTarget::File { fd, .. } = fds.first().unwrap() else {
        panic!("a combined def is a file entry");
    };
    assert!(
        fd.as_ref().unwrap().as_raw() >= MIN_SHELL_FD,
        "the open sits above the def's highest target (fd 2) and the floor",
    );
}

/// The same under strict mode: the combined target is opened once through the
/// pinned `%CWD` base fd.
#[test]
fn strict_combined_def_opens_the_target_once() {
    let (dir, _scratch) = scratch();
    std::fs::remove_file(format!("{dir}/a1")).unwrap();
    let fds = open_redirect_files(&[combined_def("a1")], &cell_with(&dir, STRICT)).unwrap();
    assert_eq!(fds.len(), 1);
    assert!(std::path::Path::new(&format!("{dir}/a1")).exists());
}

/// `noclobber` gates the combined `&>` exactly like the plain `>`: its
/// direction is `Write`, so an existing target is refused and untouched.
#[test]
fn noclobber_rejects_existing_combined_target() {
    let (dir, _scratch) = scratch();
    std::fs::write(format!("{dir}/a1"), b"keep").unwrap();
    let abs = format!("{dir}/a1");
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options |= NOCLOBBER;
    }
    let report = open_redirect_files(&[combined_def(&abs)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::Noclobber { .. }
    ));
    assert_eq!(
        std::fs::read_to_string(format!("{dir}/a1")).unwrap(),
        "keep"
    );
}

/// `noclobber` gates only a plain write: a **read** def on an existing file
/// opens, even with the option set.
#[test]
fn noclobber_does_not_gate_a_read_def() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options |= NOCLOBBER;
    }
    let abs = format!("{dir}/a1");
    let fds = open_redirect_files(&[read_def(&abs)], &cell).unwrap();
    assert_eq!(fds.len(), 1, "a read def opens under `noclobber`");
}

/// The exclusive create is `O_WRONLY`: the fresh target's fd refuses a read
/// (`EBADF`), so a flag mutant flipping the access mode is observable.
#[test]
fn noclobber_fresh_target_opens_write_only() {
    let (dir, _scratch) = scratch();
    std::fs::remove_file(format!("{dir}/a1")).unwrap();
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options |= NOCLOBBER;
    }
    let abs = format!("{dir}/a1");
    let fds = open_redirect_files(&[write_def(&abs)], &cell).unwrap();
    let OpenedTarget::File { fd, .. } = fds.first().unwrap() else {
        panic!("a fresh target is a file entry");
    };
    let mut buf = [0u8; 1];
    assert!(
        matches!(
            fd.as_ref().unwrap().read(&mut buf),
            Err(sys::SyscallError::EBADF(_))
        ),
        "the exclusive create opens write-only"
    );
}

/// The fresh target under `noclobber` is created **once**: a second exclusive
/// open of the same path would hit the file the first open just created and
/// report `Noclobber` (the two-open bug, task #251).
#[test]
fn noclobber_creates_fresh_combined_target() {
    let (dir, _scratch) = scratch();
    std::fs::remove_file(format!("{dir}/a1")).unwrap();
    let abs = format!("{dir}/a1");
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options |= NOCLOBBER;
    }
    let fds = open_redirect_files(&[combined_def(&abs)], &cell).unwrap();
    assert_eq!(fds.len(), 1, "the fresh target is opened once");
}

/// Strict opens a relative target through the pinned `%CWD` fd: the word is
/// globbed and opened at the base, so the file appears in the pinned dir.
#[test]
fn strict_relative_target_opens_through_the_base_fd() {
    let (dir, _scratch) = scratch();
    std::fs::remove_file(format!("{dir}/a1")).unwrap();
    let fds = open_redirect_files(&[write_def("a1")], &cell_with(&dir, STRICT)).unwrap();
    assert_eq!(fds.len(), 1);
    assert!(std::path::Path::new(&format!("{dir}/a1")).exists());
    // The strict re-home lands exactly on the anti-clobber floor for a
    // fd-1 def, threading `min_fd` unchanged.
    let OpenedTarget::File { fd, .. } = fds.first().unwrap() else {
        panic!("a strict target is a file entry");
    };
    assert_eq!(fd.as_ref().unwrap().as_raw(), MIN_SHELL_FD);
}

/// The strict write redirect creates its target with the `open()` wrapper's
/// create mode — `0o666` masked by the umask — so the mode line's `*` is a
/// multiply, not an add (task #229's gate run: `*`→`+` would answer `0o667`,
/// the other-execute bit, `0o645` after the mask instead of `0o644`). The umask
/// is pinned to a known value; no other row touches the process umask (the
/// `umask` rows fork), so the set/restore is unobserved.
#[test]
fn strict_redirect_create_mode_is_the_umask_masked_mode() {
    sys::umask::init();
    let old = sys::umask::set(0o022);
    let (dir, _scratch) = scratch();
    std::fs::remove_file(format!("{dir}/a1")).unwrap();
    let _fds = open_redirect_files(&[write_def("a1")], &cell_with(&dir, STRICT)).unwrap();
    let mode = std::fs::metadata(format!("{dir}/a1"))
        .unwrap()
        .permissions()
        .mode();
    sys::umask::set(old);
    // 0o666 masked by the umask 0o022 is 0o644.
    assert_eq!(
        mode & 0o7777,
        0o644,
        "the create mode is 0o666 masked by the umask"
    );
}

/// The Read direction carries no `O_CREAT`, and this kernel answers `EINVAL`
/// for a nonzero `mode` on a non-create open (measured on 7.3.8, task #723),
/// so the strict read open's mode must stay 0: the `&`→`|`/`^` mutants at the
/// mode condition hand it `0o666` and the open answers the error (rules 2/4 —
/// the bit is observed at the open's own answer).
#[test]
fn strict_read_open_carries_no_create_mode() {
    let (dir, _scratch) = scratch();
    let cell = cell_with(&dir, STRICT);
    let fds = open_redirect_files(&[read_def("a1")], &cell).unwrap();
    assert_eq!(fds.len(), 1, "the read open answers, not EINVAL");
}

/// The strict open carries `RESOLVE_NO_SYMLINKS`: a symlink target is the
/// violation (`ELOOP` → `StrictSymlinkTarget`, the target word named), while
/// the non-strict route follows the link (the pre-strict behavior, task #229).
#[test]
fn strict_redirect_rejects_a_symlink_target() {
    let (dir, _scratch) = scratch();
    std::os::unix::fs::symlink("a1", format!("{dir}/link")).unwrap();
    let report = open_redirect_files(&[write_def("link")], &cell_with(&dir, STRICT))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictSymlinkTarget { name } if name.eq_bytes(b"link")
    ));
    // The non-strict route follows the link: the target opens.
    let abs = format!("{dir}/link");
    let fds = open_redirect_files(&[write_def(&abs)], &cell_with(&dir, 0)).unwrap();
    assert_eq!(fds.len(), 1);
}

/// Strict bans an absolute target before the glob walk (the filesystem-root
/// resolution the ban exists for); the same word opens non-strict.
#[test]
fn strict_absolute_target_is_banned() {
    let (dir, _scratch) = scratch();
    let abs = format!("{dir}/a1");
    let report = open_redirect_files(&[write_def(&abs)], &cell_with(&dir, STRICT))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictAbsoluteTarget { .. }
    ));
}

/// A relative pattern is globbed at the base fd, so two matches are bash's
/// ambiguous redirect even though the process CWD holds neither name.
#[test]
fn strict_relative_pattern_multi_match_is_ambiguous() {
    let (dir, _scratch) = scratch();
    let report = open_redirect_files(&[write_def("a*")], &cell_with(&dir, STRICT))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::AmbiguousRedirect { .. }
    ));
}

/// `noclobber` under strict is the exclusive create through the base fd: an
/// existing target is refused, and the target keeps its content.
#[test]
fn strict_noclobber_rejects_existing_target() {
    let (dir, _scratch) = scratch();
    std::fs::write(format!("{dir}/a1"), b"keep").unwrap();
    let report = open_redirect_files(&[write_def("a1")], &cell_with(&dir, STRICT | NOCLOBBER))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::Noclobber { .. }
    ));
    assert_eq!(
        std::fs::read_to_string(format!("{dir}/a1")).unwrap(),
        "keep"
    );
}

/// Non-strict `noclobber` keeps its process-CWD exclusive create: an existing
/// target is refused with the same error strict mode raises.
#[test]
fn noclobber_rejects_existing_target() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options |= NOCLOBBER;
    }
    let abs = format!("{dir}/a1");
    let report = open_redirect_files(&[write_def(&abs)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::Noclobber { .. }
    ));
}

/// The process-CWD twin of `strict_noclobber_propagates_non_eexist_open_failure`:
/// an exclusive create that fails with an errno **other than** `EEXIST` (here
/// `ENOENT`: `sub/` is absent from the scratch dir) propagates the open failure,
/// so the guard on `EEXIST` stays exact (task #479's gate run). The frame names
/// the target (task #462; bash: `nodir/ghost: No such file or directory`).
#[test]
fn noclobber_propagates_non_eexist_open_failure() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options |= NOCLOBBER;
    }
    let abs = format!("{dir}/sub/ghost");
    let report = open_redirect_files(&[write_def(&abs)], &cell)
        .err()
        .unwrap();
    let OpenRedirectError::OpenTarget { name } = report.current_context() else {
        panic!(
            "expected a named open failure, got {:?}",
            report.current_context()
        );
    };
    assert_eq!(name.as_bytes().unwrap(), abs.as_bytes());
}

/// `noclobber` under strict creates a *fresh* target through the base fd: the
/// refusal above is about the existing file, not about strict mode.
#[test]
fn strict_noclobber_creates_fresh_target() {
    let (dir, _scratch) = scratch();
    let fds =
        open_redirect_files(&[write_def("fresh")], &cell_with(&dir, STRICT | NOCLOBBER)).unwrap();
    assert_eq!(fds.len(), 1);
    assert!(std::path::Path::new(&format!("{dir}/fresh")).exists());
}

/// The strict exclusive create is `O_WRONLY`: the fresh target's fd refuses
/// a read, so a flag mutant flipping the access mode is observable.
#[test]
fn strict_noclobber_fresh_target_opens_write_only() {
    let (dir, _scratch) = scratch();
    let fds =
        open_redirect_files(&[write_def("fresh")], &cell_with(&dir, STRICT | NOCLOBBER)).unwrap();
    let OpenedTarget::File { fd, .. } = fds.first().unwrap() else {
        panic!("a fresh target is a file entry");
    };
    let mut buf = [0u8; 1];
    assert!(
        matches!(
            fd.as_ref().unwrap().read(&mut buf),
            Err(sys::SyscallError::EBADF(_))
        ),
        "the strict exclusive create opens write-only"
    );
}

/// The strict exclusive create carries the `open()` wrapper's create mode
/// (`0o666`): under a zero umask the fresh file's mode is exactly `0o666`.
#[test]
fn strict_noclobber_fresh_target_mode_is_0o666() {
    sys::umask::init();
    let old = sys::umask::set(0);
    let (dir, _scratch) = scratch();
    let _fds =
        open_redirect_files(&[write_def("fresh")], &cell_with(&dir, STRICT | NOCLOBBER)).unwrap();
    let mode = std::fs::metadata(format!("{dir}/fresh"))
        .unwrap()
        .permissions()
        .mode();
    sys::umask::set(old);
    assert_eq!(mode & 0o7777, 0o666, "the exclusive create's mode is 0o666");
}

/// The strict second attempt opens write-only: a FIFO under strict
/// `noclobber` (a drainer thread unblocks the write open) accepts a write
/// and refuses a read, so a stripped-flag mutant flipping the access mode
/// is observable.
#[test]
fn strict_noclobber_second_attempt_opens_write_only() {
    let (dir, _scratch) = scratch();
    sys::fileat::mkfifoat(
        sys::AtFd::cwd(),
        CString::new(format!("{dir}/fifo")).unwrap().as_c_str(),
        0o666,
    )
    .unwrap();
    let fifo = format!("{dir}/fifo");
    let drainer_fifo = fifo.clone();
    std::thread::spawn(move || {
        if let Ok(mut f) = std::fs::File::open(&drainer_fifo) {
            let mut buf = [0u8; 16];
            loop {
                match std::io::Read::read(&mut f, &mut buf) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        }
    });
    let fds =
        open_redirect_files(&[write_def("fifo")], &cell_with(&dir, STRICT | NOCLOBBER)).unwrap();
    let OpenedTarget::File { fd, .. } = fds.first().unwrap() else {
        panic!("a FIFO is a file entry");
    };
    let fd = fd.as_ref().unwrap();
    fd.write_all(b"x").unwrap();
    let mut buf = [0u8; 1];
    assert!(
        matches!(fd.read(&mut buf), Err(sys::SyscallError::EBADF(_))),
        "the strict second attempt opens write-only"
    );
}

/// A strict noclobber open that fails with an errno other than `EEXIST` (here
/// `ENOENT`: the parent dir `sub/` is absent under the pinned base) propagates
/// the open failure with its own errno — `Noclobber` is only the `EEXIST`
/// refusal, so the guard on that errno must stay exact. The frame names the
/// resolved target word, as the strict base's relative form (task #462).
#[test]
fn strict_noclobber_propagates_non_eexist_open_failure() {
    let (dir, _scratch) = scratch();
    let report = open_redirect_files(
        &[write_def("sub/ghost")],
        &cell_with(&dir, STRICT | NOCLOBBER),
    )
    .err()
    .unwrap();
    let OpenRedirectError::OpenTarget { name } = report.current_context() else {
        panic!(
            "expected a named open failure, got {:?}",
            report.current_context()
        );
    };
    assert_eq!(name.as_bytes().unwrap(), b"sub/ghost");
}

/// The target word as the parser builds it: the word, its own mask, its
/// zero-byte quote spans and its `quoted` flag (task #278).
fn word_def(word: &str, quoted: bool) -> RedirectDef {
    RedirectDef {
        export_to: 1,
        extra_to: None,
        direction: RedirectDirection::Write,
        source: RedirectSource::path_word(
            ShortCStr::from_vec(word.as_bytes().to_vec()).unwrap(),
            vec![Unquoted; word.len()],
            Vec::new(),
            quoted,
        ),
    }
}

/// A shell variable the target word can expand: `$name` reads `state.strings`.
fn set_var(cell: &ForkCell<ShellState>, name: &str, value: &str) {
    let mut state = cell.borrow_mut().unwrap();
    state.strings.insert(
        ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap(),
        sys::ImportedStr::shell(ShortCStr::from_vec(value.as_bytes().to_vec()).unwrap()),
    );
}

/// One field, expanded: the file named by the variable opens, not the word.
#[test]
fn expanded_target_opens_the_name_it_produces() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "n", &format!("{dir}/a1"));
    let fds = open_redirect_files(&[word_def("$n", false)], &cell).unwrap();
    assert_eq!(fds.len(), 1);
    assert!(
        !std::path::Path::new(&format!("{dir}/$n")).exists(),
        "the word as written never becomes a file"
    );
}

/// bash's one-name rule, the 0-field arm: `> $(true)` / `> $empty` is an
/// ambiguous redirect, and nothing is opened.
#[test]
fn zero_field_target_is_ambiguous() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "empty", "");
    let report = open_redirect_files(&[word_def("$empty", false)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::AmbiguousRedirect { .. }
    ));
    assert!(
        std::fs::read_dir(dir)
            .unwrap()
            .all(|e| e.unwrap().file_name() != "empty")
    );
}

/// The >1-field arm: `n="a b"; > $n` is bash's ambiguous redirect too.
#[test]
fn multi_field_target_is_ambiguous() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "two", &format!("{dir}/a1 {dir}/a2"));
    let report = open_redirect_files(&[word_def("$two", false)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::AmbiguousRedirect { .. }
    ));
}

/// A target whose expansion **fails** carries the substitution error under
/// `TargetExpand`, and the cause stays in the chain: `$((1/0))` is the arith
/// division error, not an ambiguous redirect and not an open (the integration
/// pin is `tests/redirect.rs::a_failing_target_expansion_keeps_its_cause`).
#[test]
fn a_failing_expansion_reports_target_expand() {
    let (_dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    let report = open_redirect_files(&[word_def("$((1/0))", false)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::TargetExpand
    ));
    // The cause survives the `change_context`: the rendered chain names the
    // arith error (LESSONS §4: one `change_context`, the chain stays readable).
    assert!(
        format!("{report:?}").contains("division"),
        "the arith cause must stay in the chain, got {report:?}"
    );
}

/// Strict mode's absolute ban runs on the **expansion**: `> $abs` under strict
/// is the ban, not a filesystem-root open (the hole strict mode exists to
/// close, README "Strict mode").
#[test]
fn strict_ban_runs_on_the_expanded_field() {
    let (dir, _scratch) = scratch();
    let cell = cell_with(&dir, STRICT);
    set_var(&cell, "abs", &format!("{dir}/ghost"));
    let report = open_redirect_files(&[word_def("$abs", false)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictAbsoluteTarget { .. }
    ));
    assert!(
        !std::path::Path::new(&format!("{dir}/ghost")).exists(),
        "the ban runs before any filesystem access"
    );
}

/// A relative expansion is globbed at the pinned `%CWD` base, not at the
/// process CWD: two matches under the base are the ambiguous redirect.
#[test]
fn expanded_target_globs_at_the_strict_base() {
    let (dir, _scratch) = scratch();
    let cell = cell_with(&dir, STRICT);
    set_var(&cell, "pat", "a*");
    let report = open_redirect_files(&[word_def("$pat", false)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::AmbiguousRedirect { .. }
    ));
}

/// The shared no-match policy on an expanded pattern field (task #369,
/// measured against bash): `nullglob` deletes the field — 0 names is the
/// `ambiguous redirect` and nothing is created; `failglob` errors naming the
/// field, and wins when both are set; `set -f` keeps the pattern verbatim, so
/// the list is never empty, the policy is never consulted, and the literal
/// word opens.
#[test]
fn expanded_pattern_no_match_follows_the_shared_policy() {
    let (dir, _scratch) = scratch();
    let pat = format!("{dir}/zzz*");
    // nullglob: the no-match field is deleted, 0 names is ambiguous.
    let cell = cell_with(&dir, NULLGLOB);
    set_var(&cell, "pat", &pat);
    let report = open_redirect_files(&[word_def("$pat", false)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::AmbiguousRedirect { .. }
    ));
    assert!(
        !std::path::Path::new(&pat).exists(),
        "the deleted field never becomes a file"
    );
    // failglob (and both options set — failglob wins): the miss is the
    // field's own error, named with the field.
    for opts in [FAILGLOB, FAILGLOB | NULLGLOB] {
        let cell = cell_with(&dir, opts);
        set_var(&cell, "pat", &pat);
        let report = open_redirect_files(&[word_def("$pat", false)], &cell)
            .err()
            .unwrap();
        let OpenRedirectError::GlobNoMatch { name } = report.current_context() else {
            panic!("expected GlobNoMatch, got {:?}", report.current_context());
        };
        assert_eq!(name.as_bytes().unwrap(), pat.as_bytes());
    }
    // set -f + failglob: the pattern passes through verbatim, so the literal
    // word opens (bash: `set -f` outranks both).
    let cell = cell_with(&dir, NOGLOB | FAILGLOB);
    set_var(&cell, "pat", &pat);
    let fds = open_redirect_files(&[word_def("$pat", false)], &cell).unwrap();
    assert_eq!(fds.len(), 1);
    assert!(std::path::Path::new(&pat).exists());
}

/// The policy is **per field**, not per word (task #369, bash: `> $(echo
/// "zzz* w")` under `nullglob` opens `w`): the deleted field contributes 0
/// names, the surviving one its own — and `failglob` still names the miss.
#[test]
fn the_no_match_policy_is_per_field() {
    let (dir, _scratch) = scratch();
    let two = format!("{dir}/zzz* {dir}/w");
    let cell = cell_with(&dir, NULLGLOB);
    set_var(&cell, "pat", &two);
    let fds = open_redirect_files(&[word_def("$pat", false)], &cell).unwrap();
    assert_eq!(fds.len(), 1);
    assert!(std::path::Path::new(&format!("{dir}/w")).exists());
    assert!(
        !std::path::Path::new(&format!("{dir}/zzz*")).exists(),
        "the deleted field stays deleted"
    );
    // The same word under failglob: the miss is the first field's error.
    let cell = cell_with(&dir, FAILGLOB);
    set_var(&cell, "pat", &two);
    let report = open_redirect_files(&[word_def("$pat", false)], &cell)
        .err()
        .unwrap();
    let OpenRedirectError::GlobNoMatch { name } = report.current_context() else {
        panic!("expected GlobNoMatch, got {:?}", report.current_context());
    };
    assert_eq!(name.as_bytes().unwrap(), format!("{dir}/zzz*").as_bytes());
}

/// The `%` byte stays out of the target's trigger gate (measured bash parity):
/// a `%`-only word never reaches the substitution, so `> a%b` is the literal
/// file name and the `%fd` arm never runs on it.
#[test]
fn percent_only_target_keeps_the_literal_fast_path() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    let abs = format!("{dir}/a%b");
    let fds = open_redirect_files(&[write_def(&abs)], &cell).unwrap();
    assert_eq!(fds.len(), 1);
    assert!(std::path::Path::new(&abs).exists());
}

/// `noclobber` on an expanded name refuses, and names the **expanded** target
/// (bash: `set -C; n=f; echo hi > $n` → `f: cannot overwrite existing file`).
#[test]
fn noclobber_reports_the_expanded_target_name() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options |= NOCLOBBER;
    }
    let abs = format!("{dir}/a1");
    set_var(&cell, "n", &abs);
    let report = open_redirect_files(&[word_def("$n", false)], &cell)
        .err()
        .unwrap();
    let OpenRedirectError::Noclobber { name } = report.current_context() else {
        panic!(
            "expected a noclobber refusal, got {:?}",
            report.current_context()
        );
    };
    assert_eq!(name.as_bytes().unwrap(), abs.as_bytes());
}

/// A plain write def on an explicit target fd (the order pins below need the
/// fd-2 half of the pair, which `write_def` fixes to fd 1).
fn write_def_to(export_to: i32, path: &str) -> RedirectDef {
    RedirectDef {
        export_to,
        extra_to: None,
        direction: RedirectDirection::Write,
        source: RedirectSource::path(
            ShortCStr::from_vec(path.as_bytes().to_vec()).unwrap(),
            Vec::new(),
        ),
    }
}

/// The open pre-pass runs in the order the defs were **written** and stops at
/// the first failure, so the losers' side effects follow that order too:
/// `echo x 2>missing/dir/e >f` never opens `f`, and bash creates no `f`
/// either (rc 1). A fd-sorted def list opens fd 1's target first, so `f` is
/// truncated (here: emptied) before the fd-2 open fails — a filesystem effect
/// of a redirection the command never applied. See
/// LESSONS: "POSIX redirect order is observable" (task #337); the integration
/// twin is
/// `tests/redirect.rs::an_earlier_failed_open_creates_no_later_target`.
#[test]
fn opens_run_in_source_order_and_stop_at_the_first_failure() {
    let (dir, _scratch) = scratch();
    std::fs::write(format!("{dir}/a1"), b"keep\n").unwrap();
    let cell = ForkCell::new(ShellState::new());
    let defs = vec![
        write_def_to(2, &format!("{dir}/nope/dir/e")),
        write_def_to(1, &format!("{dir}/a1")),
    ];
    let report = open_redirect_files(&defs, &cell).err().unwrap();
    let OpenRedirectError::OpenTarget { name } = report.current_context() else {
        panic!(
            "expected a named open failure, got {:?}",
            report.current_context()
        );
    };
    assert_eq!(
        name.as_bytes().unwrap(),
        format!("{dir}/nope/dir/e").as_bytes(),
        "the fd-2 open of a missing directory names its target"
    );
    assert_eq!(
        std::fs::read_to_string(format!("{dir}/a1")).unwrap(),
        "keep\n",
        "the later target is never opened, so it keeps its bytes"
    );
}

// --- the magic decision on the final expanded name (task #479) --------------

/// The decision runs once, on the final expanded name: a word whose expansion
/// produces the magic form flags the entry **and opens nothing** — the def's
/// `open()` is the resolver's, run at its point in the walk (task #482), so
/// the pass hands over an entry without an fd. This is the killer for that
/// pass→resolver hand-off.
#[test]
fn an_expanded_magic_word_flags_the_entry_and_opens_nothing() {
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "p", "/dev/fd/1");
    let entries = open_redirect_files(&[word_def("$p", false)], &cell).unwrap();
    let OpenedTarget::File { fd, magic } = entries.first().unwrap() else {
        panic!("a magic word is a file entry");
    };
    assert_eq!(*magic, Some(("/dev/fd/", 1)));
    assert!(fd.is_none(), "the magic word's open is the resolver's");
}

/// The other arm of the decision: an ordinary word leaves the flag `None` and
/// keeps the pass's own real pre-open, even though its open runs through the
/// very same pipeline.
#[test]
fn an_ordinary_word_leaves_the_flag_none() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    let abs = format!("{dir}/a1");
    let entries = open_redirect_files(&[write_def(&abs)], &cell).unwrap();
    let OpenedTarget::File { fd, magic } = entries.first().unwrap() else {
        panic!("an ordinary word is a file entry");
    };
    assert_eq!(*magic, None);
    fd.as_ref().unwrap().verify().unwrap();
}

/// The parser stores the word **without its quotes**, so the quoted spelling
/// flags exactly like the plain canonical one (the row bash already matched).
#[test]
fn a_quoted_magic_word_flags_the_entry() {
    let cell = ForkCell::new(ShellState::new());
    let entries = open_redirect_files(&[word_def("/dev/fd/1", true)], &cell).unwrap();
    assert!(matches!(
        entries.first().unwrap(),
        OpenedTarget::File {
            magic: Some(("/dev/fd/", 1)),
            ..
        }
    ));
}

/// Escape pairs fold before the decision (POSIX 2.2.1: bash's tokenizer folds
/// them at tokenization), so the folded name is magic too.
#[test]
fn an_escape_folded_magic_word_flags_the_entry() {
    let cell = ForkCell::new(ShellState::new());
    let entries = open_redirect_files(&[write_def("/dev/fd/\\1")], &cell).unwrap();
    assert!(matches!(
        entries.first().unwrap(),
        OpenedTarget::File {
            magic: Some(("/dev/fd/", 1)),
            ..
        }
    ));
}

/// Strict mode's absolute ban runs **before** the decision, on the word (fast
/// path) or every expanded field (substitution path), so no magic name can
/// exist under strict: the expanded magic word is the ban, and the relative
/// word's entry keeps the flag `None`.
#[test]
fn strict_bans_the_expanded_magic_word_before_the_flag() {
    let (dir, _scratch) = scratch();
    let cell = cell_with(&dir, STRICT);
    set_var(&cell, "m", "/dev/fd/1");
    let report = open_redirect_files(&[word_def("$m", false)], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictAbsoluteTarget { .. }
    ));
    let entries = open_redirect_files(&[write_def("a1")], &cell_with(&dir, STRICT)).unwrap();
    assert!(matches!(
        entries.first().unwrap(),
        OpenedTarget::File { magic: None, .. }
    ));
}

/// `set -C` on an **expanded** magic word: the pass flags the entry and
/// opens nothing — the refusal itself is the resolver's, run at its point
/// in the walk against the fd state the preceding defs leave (task #482,
/// task #846). The resolver-side refusal on a regular-backed word and the
/// pipe-backed open are pinned in `redirect/resolve/tests.rs`; the harness's
/// fd 1 backs no unit test (LESSONS: "The noclobber check rides the opened
/// fd, not the path"), so this row spells its word with an fd it owns and
/// asserts only the flag, never the verdict.
#[test]
fn noclobber_flags_an_expanded_magic_word_and_opens_nothing() {
    let (dir, _scratch) = scratch();
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.options |= NOCLOBBER;
    }
    let backed = sys::openat2::open(
        CString::new(format!("{dir}/a1")).unwrap().as_c_str(),
        O_RDONLY,
    )
    .unwrap();
    let word = format!("/dev/fd/{}", backed.as_raw());
    set_var(&cell, "p", &word);
    let entries = open_redirect_files(&[word_def("$p", false)], &cell).unwrap();
    let OpenedTarget::File { fd, magic } = entries.first().unwrap() else {
        panic!("a magic word is a file entry");
    };
    assert_eq!(*magic, Some(("/dev/fd/", backed.as_raw())));
    assert!(fd.is_none(), "the noclobber magic open is the resolver's");
}

// --- noclobber's fd classification on non-regular targets (tasks #480, #846)
//
// bash refuses only **regular** files (rows measured 2026-11-10 against bash
// 5.3.9 — the kernel answers `EEXIST` to `O_CREAT|O_EXCL` for **all** of
// these types, so the gate is a classification of the opened fd, not kernel
// leniency). A FIFO has no unit row: its open blocks without a reader. Each
// non-strict row has a strict twin through `cell_with(&dir, STRICT |
// NOCLOBBER)` with a relative word; the twin reaches the same target **type**
// through a symlink in the scratch dir (strict bans absolute words; the link
// bodies may be absolute, and `openat2` runs with `RESOLVE_NO_SYMLINKS`, so
// the link itself is the strict violation). The end-to-end rows live in
// `safe/fdshell/tests/redirect.rs`.

/// A non-strict cell with `noclobber` set (the pattern of the rows above).
fn noclobber_cell() -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().options |= NOCLOBBER;
    cell
}

/// The classification judges the symlink **through** the link: the second
/// attempt follows it and the opened fd's `fstat` is a regular file, so the
/// refusal, and the file keeps its bytes — an `lstat`-style probe would
/// open the link and truncate the existing file.
#[test]
fn noclobber_refuses_a_symlink_to_a_regular_file() {
    let (dir, _scratch) = scratch();
    std::fs::write(format!("{dir}/a1"), b"keep").unwrap();
    std::os::unix::fs::symlink("a1", format!("{dir}/link")).unwrap();
    let abs = format!("{dir}/link");
    let report = open_redirect_files(&[write_def(&abs)], &noclobber_cell())
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::Noclobber { .. }
    ));
    assert_eq!(
        std::fs::read_to_string(format!("{dir}/a1")).unwrap(),
        "keep"
    );
}

/// Strict: the second attempt carries `RESOLVE_NO_SYMLINKS`, so the link
/// itself answers `ELOOP` before any `fstat` — the strict violation, not a
/// `Noclobber` refusal (task #846).
#[test]
fn strict_noclobber_rejects_a_symlink_to_a_regular_file() {
    let (dir, _scratch) = scratch();
    std::fs::write(format!("{dir}/a1"), b"keep").unwrap();
    std::os::unix::fs::symlink("a1", format!("{dir}/link")).unwrap();
    let report = open_redirect_files(&[write_def("link")], &cell_with(&dir, STRICT | NOCLOBBER))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictSymlinkTarget { .. }
    ));
    assert_eq!(
        std::fs::read_to_string(format!("{dir}/a1")).unwrap(),
        "keep"
    );
}

/// An existing **character device** opens, not refused (bash rc 0, measured):
/// the second attempt's `fstat` is not regular, and the kernel's `EEXIST` is
/// not a refusal.
#[test]
fn noclobber_opens_an_existing_character_device() {
    let (_dir, _scratch) = scratch();
    let fds = open_redirect_files(&[write_def("/dev/null")], &noclobber_cell()).unwrap();
    assert_eq!(
        fds.len(),
        1,
        "the second attempt opens the character device"
    );
}

/// An existing **character device** is not refused by the fd classification
/// (bash rc 0, measured) — but under strict's resolve flag the symlink itself
/// is the violation: the second attempt rejects the link with `ELOOP` → the
/// strict violation (task #229). The non-strict twin above still opens
/// through the link.
#[test]
fn strict_noclobber_rejects_a_symlink_to_the_character_device() {
    let (dir, _scratch) = scratch();
    std::os::unix::fs::symlink("/dev/null", format!("{dir}/lnull")).unwrap();
    let report = open_redirect_files(&[write_def("lnull")], &cell_with(&dir, STRICT | NOCLOBBER))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictSymlinkTarget { .. }
    ));
}

/// A **pipe** reached through the magic form is not refused (the task's row:
/// bash rc 0, prints `e`) — and the pass **flags, does not open**: the entry
/// is pushed without an fd, the def's open being the resolver's (task #482).
/// The test owns the pipe (`pipe2`, the pattern the crate's tests use) — the
/// harness's fd 1 is not a test's to assert on (LESSONS: "The noclobber check
/// rides the opened fd, not the path").
#[test]
fn noclobber_opens_a_pipe_reached_through_the_magic_form() {
    let (_dir, _scratch) = scratch();
    let (_rd, wr) = pipe2(0).unwrap();
    let word = format!("/dev/fd/{}", wr.as_raw());
    let fds = open_redirect_files(&[write_def(&word)], &noclobber_cell()).unwrap();
    assert_eq!(fds.len(), 1, "the entry is still the pass's one per def");
    assert!(
        matches!(fds.first().unwrap(), OpenedTarget::File { fd: None, .. }),
        "flags, does not open"
    );
}

/// The non-strict pipe row's strict twin: the second attempt reaches the
/// open, and under strict's resolve flag the open rejects the link — the
/// symlink is the violation, whatever it points at (task #229).
#[test]
fn strict_noclobber_rejects_a_symlink_to_the_pipe() {
    let (dir, _scratch) = scratch();
    let (_rd, wr) = pipe2(0).unwrap();
    std::os::unix::fs::symlink(
        format!("/proc/self/fd/{}", wr.as_raw()),
        format!("{dir}/lpipe"),
    )
    .unwrap();
    let report = open_redirect_files(&[write_def("lpipe")], &cell_with(&dir, STRICT | NOCLOBBER))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictSymlinkTarget { .. }
    ));
}

/// A **directory** is not refused either: the second attempt opens it and the
/// kernel's own errno answers (bash: `Is a directory`, rc 1), under a frame
/// that names the target (task #462).
#[test]
fn noclobber_reports_the_errno_on_a_directory() {
    let (dir, _scratch) = scratch();
    std::fs::create_dir(format!("{dir}/sub")).unwrap();
    let abs = format!("{dir}/sub");
    let report = open_redirect_files(&[write_def(&abs)], &noclobber_cell())
        .err()
        .unwrap();
    assert!(
        matches!(
            report.current_context(),
            OpenRedirectError::OpenTarget { name } if name.eq_bytes(abs.as_bytes())
        ),
        "the second-attempt open of a directory names it: {:?}",
        report.current_context()
    );
}

/// The non-strict directory row's strict twin: the second attempt reaches
/// the open, and under strict's resolve flag the open rejects the link — the
/// symlink is the violation, so the kernel's `EISDIR` no longer answers here
/// (task #229).
#[test]
fn strict_noclobber_rejects_a_symlink_to_a_directory() {
    let (dir, _scratch) = scratch();
    std::fs::create_dir(format!("{dir}/sub")).unwrap();
    std::os::unix::fs::symlink("sub", format!("{dir}/ldir")).unwrap();
    let report = open_redirect_files(&[write_def("ldir")], &cell_with(&dir, STRICT | NOCLOBBER))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictSymlinkTarget { .. }
    ));
}

/// A **dangling symlink**, pinned deliberately against bash (bash refuses
/// via its exclusive arm; task #846): the exclusive create answers `EEXIST`
/// for the link itself, and the second attempt — `O_CREAT` masked off —
/// follows the link and answers the kernel's `ENOENT`, under a frame naming
/// the target. Nothing is created either way.
#[test]
fn noclobber_reports_enoent_on_a_dangling_symlink() {
    let (dir, _scratch) = scratch();
    std::os::unix::fs::symlink("ghost", format!("{dir}/link")).unwrap();
    let abs = format!("{dir}/link");
    let report = open_redirect_files(&[write_def(&abs)], &noclobber_cell())
        .err()
        .unwrap();
    assert!(
        matches!(
            report.current_context(),
            OpenRedirectError::OpenTarget { name } if name.eq_bytes(abs.as_bytes())
        ),
        "the dangling link answers ENOENT: {:?}",
        report.current_context()
    );
    assert!(
        !std::path::Path::new(&format!("{dir}/ghost")).exists(),
        "nothing is created through the dangling link"
    );
}

/// The strict dangling-symlink pin: the second attempt carries
/// `RESOLVE_NO_SYMLINKS`, so the link answers `ELOOP` and the strict
/// violation — still nothing created.
#[test]
fn strict_noclobber_reports_symlink_target_on_a_dangling_symlink() {
    let (dir, _scratch) = scratch();
    std::os::unix::fs::symlink("ghost", format!("{dir}/ldang")).unwrap();
    let report = open_redirect_files(&[write_def("ldang")], &cell_with(&dir, STRICT | NOCLOBBER))
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::StrictSymlinkTarget { .. }
    ));
    assert!(
        !std::path::Path::new(&format!("{dir}/ghost")).exists(),
        "nothing is created through the dangling link"
    );
}

/// A `&`-operator's operand word def (task #370): the open pass resolves the
/// word and classifies it. `io_number` is the operator's own answer and
/// `direction` the file arm's flags.
fn dup_word_def(word: &str, io_number: bool, direction: RedirectDirection) -> RedirectDef {
    RedirectDef {
        export_to: 2,
        extra_to: None,
        direction,
        source: RedirectSource::dup_word(
            ShortCStr::from_vec(word.as_bytes().to_vec()).unwrap(),
            vec![Unquoted; word.len()],
            Vec::new(),
            false,
            io_number,
        ),
    }
}

/// The classifier's answers on the **resolved name** (a unit test runs no
/// command substitution, so the word *is* the name): all digits dup, `-`
/// closes, and anything else is a file only when the operator carries no
/// io-number and the direction is `>` (task #370).
#[test]
fn a_dup_word_classifies_on_its_resolved_name() {
    let cell = ForkCell::new(ShellState::new());
    for (name, want) in [("1", 1i32), ("01", 1), ("0", 0), ("12", 12)] {
        let fds = open_redirect_files(
            &[dup_word_def(name, false, RedirectDirection::Write)],
            &cell,
        )
        .unwrap();
        assert!(
            matches!(fds.first(), Some(OpenedTarget::Dup(n)) if *n == want),
            "name={name}"
        );
    }
    let fds =
        open_redirect_files(&[dup_word_def("-", false, RedirectDirection::Write)], &cell).unwrap();
    assert!(matches!(fds.first(), Some(OpenedTarget::Close)));
    // The io-number spelling and the `<&` side are bash's `ambiguous redirect`,
    // named as written; a sign is not a number, so `+1` is a file word.
    for (word, io_number, direction) in [
        ("x", true, RedirectDirection::Write),
        ("x", false, RedirectDirection::Read),
        ("x", true, RedirectDirection::Read),
    ] {
        let report = open_redirect_files(&[dup_word_def(word, io_number, direction)], &cell)
            .err()
            .unwrap();
        assert!(
            matches!(
                report.current_context(),
                OpenRedirectError::AmbiguousRedirect { .. }
            ),
            "word={word} io={io_number} dir={direction:?}"
        );
    }
    let (dir, _scratch) = scratch();
    let name = format!("{}/a1", dir);
    let fds = open_redirect_files(
        &[dup_word_def(&name, false, RedirectDirection::Write)],
        &cell,
    )
    .unwrap();
    assert!(matches!(
        fds.first(),
        Some(OpenedTarget::File { fd: Some(_), .. })
    ));
    // The signed name lives in the scratch dir: a bare `+1` would resolve
    // against the unit test's cwd and drop a file in the source tree.
    let signed = format!("{dir}/+1");
    let fds = open_redirect_files(
        &[dup_word_def(&signed, false, RedirectDirection::Write)],
        &cell,
    )
    .unwrap();
    assert!(
        matches!(fds.first(), Some(OpenedTarget::File { .. })),
        "a sign is not a number"
    );
}
