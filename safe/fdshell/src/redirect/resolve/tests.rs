#![allow(clippy::unwrap_used)]
use super::*;
use crate::mask::MaskBit::{Quoted, Unquoted};
use crate::redirect::{MIN_SHELL_FD, OpenedTarget, RedirectDirection, RedirectSource};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use sys::LocalFd;
use testutil::{Scratch, scratch};

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn dup_of(r: &Redirect) -> &LocalFd {
    match r {
        Redirect::Dup { local, .. } => local,
        Redirect::Close { .. } => panic!("expected Dup"),
    }
}

#[test]
fn out_of_range_export_to_is_actionable_error() {
    let c = cell();
    let fd = sys::openat2::open(c"/dev/null", sys::fcntl::O_RDONLY).unwrap();
    {
        let mut state = c.borrow_mut().unwrap();
        state.fds.insert(
            c"x".into(),
            crate::state::FdVar {
                fd,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }
    let report = resolve_redirects(&[RedirectDef::var(i32::MAX, c"x")], &[], &[], &c)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::FdNumberOutOfRange
    ));
}

#[test]
fn out_of_range_path_redirect_is_actionable_error() {
    let c = cell();
    let report = resolve_redirects(&[RedirectDef::write_path(i32::MAX, c"f")], &[], &[], &c)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::FdNumberOutOfRange
    ));
}

#[test]
fn unknown_var_source_names_the_missing_variable() {
    let c = cell();
    let report = resolve_redirects(&[RedirectDef::var(99, c"nope")], &[], &[], &c)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::VarNotFound { var } if var.eq_bytes(b"nope")
    ));
}

#[test]
fn dup_redirect_clones_open_fd() {
    let c = cell();
    let resolved = resolve_redirects(&[RedirectDef::dup(7, 1)], &[], &[], &c).unwrap();
    let r = resolved.first().unwrap();
    assert!(matches!(r, Redirect::Dup { export_to: 7, .. }));
    assert!(dup_of(r).verify().is_ok());
    // The clone lands exactly on the anti-clobber floor for a fd-7 def
    // (max_target + 1 is below the shell floor).
    assert_eq!(dup_of(r).as_raw(), MIN_SHELL_FD);
}

#[test]
fn dup_redirect_closed_source_is_actionable_error() {
    let c = cell();
    let report = resolve_redirects(&[RedirectDef::dup(7, 999)], &[], &[], &c)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::FdNotOpen { n: 999 }
    ));
}

#[test]
fn close_redirect_closes_the_fd() {
    let c = cell();
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    let n = rd.as_raw();
    let resolved = resolve_redirects(&[RedirectDef::close(n)], &[], &[], &c).unwrap();
    assert!(matches!(
        resolved.first().unwrap(),
        Redirect::Close { export_to: _n } if *_n == n
    ));
    resolved.first().unwrap().export().unwrap();
    let probe = match sys::ImportedFd::from_number(n) {
        Ok(_) => panic!("expected closed fd to fail validation"),
        Err(e) => e,
    };
    assert!(matches!(
        probe.current_context(),
        sys::ImportedFdError::GetFlags
    ));
}

#[test]
fn here_string_expands_word_and_appends_newline() {
    let c = cell();
    {
        let mut state = c.borrow_mut().unwrap();
        state.strings.insert(
            c"x".into(),
            sys::ImportedStr::new(c"hello".into(), sys::Trace::boundary(sys::Origin::Shell)),
        );
    }
    let redirects = vec![RedirectDef::here_string(
        0,
        c"$x",
        vec![Unquoted; 2],
        Vec::new(),
    )];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let r = resolved.first().unwrap();
    assert!(matches!(r, Redirect::Dup { export_to: 0, .. }));
    // The here-string source lands exactly on the anti-clobber floor.
    assert_eq!(dup_of(r).as_raw(), MIN_SHELL_FD);
    let mut buf = [0u8; 16];
    let n = dup_of(r).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"hello\n");
}

#[test]
fn here_string_empty_word_is_bare_newline() {
    let c = cell();
    let redirects = vec![RedirectDef::here_string(0, c"", Vec::new(), Vec::new())];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let r = resolved.first().unwrap();
    let mut buf = [0u8; 16];
    let n = dup_of(r).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"\n");
}

#[test]
fn here_string_reads_back_to_eof() {
    let c = cell();
    let redirects = vec![RedirectDef::here_string(
        0,
        c"abc",
        vec![Unquoted; 3],
        Vec::new(),
    )];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let r = resolved.first().unwrap();
    let mut buf = [0u8; 16];
    let n = dup_of(r).read(&mut buf).unwrap();
    assert_eq!(n, 4);
    let n = dup_of(r).read(&mut buf).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn here_string_quoted_escape_pair_keeps_the_backslash() {
    // `cat <<<"a\ b"`: the word's mask is all-quoted, so the POSIX 2.2.2 arm
    // keeps the backslash of a `\<char>` pair that is not `\$`, `\\` or `` \` ``
    // (bash prints `a\ b`; the empty mask printed `a b` — task #269).
    let c = cell();
    let redirects = vec![RedirectDef::here_string(
        0,
        c"a\\ b",
        vec![Quoted; 4],
        Vec::new(),
    )];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let mut buf = [0u8; 16];
    let n = dup_of(resolved.first().unwrap()).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"a\\ b\n");
}

#[test]
fn here_string_unquoted_escape_pair_folds_the_backslash() {
    // The same word unmasked folds its escape pair (POSIX 2.2.1), the shape of
    // `cat <<<a\ b`, where bash prints `a b` too.
    let c = cell();
    let redirects = vec![RedirectDef::here_string(
        0,
        c"a\\ b",
        Vec::new(),
        Vec::new(),
    )];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let mut buf = [0u8; 16];
    let n = dup_of(resolved.first().unwrap()).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"a b\n");
}

/// The `N<<<word` form's source memfd takes the same minimum as the here-doc's
/// (`numbered_here_doc_source_sits_above_the_export_targets`): with the
/// io-number prefix the target is user-visible, so a source allocated on `N`
/// would make the `dup2` a no-op and its `Drop` close the target (LESSONS
/// "any new source-allocating redirect arm must take the same minimum";
/// task #312).
#[test]
fn numbered_here_string_source_sits_above_the_export_targets() {
    let c = cell();
    let redirects = vec![
        RedirectDef::dup(5, 1),
        RedirectDef::here_string(3, c"body", vec![Unquoted; 4], Vec::new()),
    ];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let src = resolved
        .iter()
        .find(|r| matches!(r, Redirect::Dup { export_to: 3, .. }))
        .unwrap();
    assert!(
        dup_of(src).as_raw() > 5,
        "the source fd {} must be above the highest export target",
        dup_of(src).as_raw()
    );
    let mut buf = [0u8; 16];
    let n = dup_of(src).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"body\n");
}

#[test]
fn here_doc_body_is_a_quoted_context() {
    // A heredoc body is expanded as a quoted context (POSIX 2.2 "the
    // here-document is equivalent to double-quoting"): `a\ b` keeps its
    // backslash, and `$( … )` still runs (bash: `a\ b`).
    let c = cell();
    let redirects = vec![RedirectDef::here_doc(0, c"a\\ b\n", true)];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    // The here-doc source lands exactly on the anti-clobber floor.
    assert_eq!(dup_of(resolved.first().unwrap()).as_raw(), MIN_SHELL_FD);
    let mut buf = [0u8; 16];
    let n = dup_of(resolved.first().unwrap()).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"a\\ b\n");
}

#[test]
fn here_doc_quoted_delimiter_body_stays_verbatim() {
    let c = cell();
    let redirects = vec![RedirectDef::here_doc(0, c"a\\ b $(echo hi)\n", false)];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let mut buf = [0u8; 32];
    let n = dup_of(resolved.first().unwrap()).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"a\\ b $(echo hi)\n");
}

#[test]
fn here_doc_writes_body_verbatim_without_newline() {
    let c = cell();
    let redirects = vec![RedirectDef::here_doc(0, c"ab\n", true)];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let r = resolved.first().unwrap();
    assert!(matches!(r, Redirect::Dup { export_to: 0, .. }));
    let mut buf = [0u8; 16];
    let n = dup_of(r).read(&mut buf).unwrap();
    assert_eq!(
        buf.get(..n).unwrap(),
        b"ab\n",
        "the body is written verbatim, with no extra newline"
    );
    assert_eq!(dup_of(r).read(&mut buf).unwrap(), 0);
}

#[test]
fn here_doc_empty_body_is_zero_bytes() {
    let c = cell();
    let redirects = vec![RedirectDef::here_doc(0, c"", false)];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let r = resolved.first().unwrap();
    let mut buf = [0u8; 16];
    assert_eq!(dup_of(r).read(&mut buf).unwrap(), 0);
}

#[test]
fn here_doc_unquoted_delimiter_expands() {
    let c = cell();
    {
        let mut state = c.borrow_mut().unwrap();
        state.strings.insert(
            c"x".into(),
            sys::ImportedStr::new(c"world".into(), sys::Trace::boundary(sys::Origin::Shell)),
        );
    }
    let redirects = vec![RedirectDef::here_doc(0, c"hi $x\n", true)];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let r = resolved.first().unwrap();
    let mut buf = [0u8; 16];
    let n = dup_of(r).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"hi world\n");
}

#[test]
fn here_doc_quoted_delimiter_is_literal() {
    let c = cell();
    {
        let mut state = c.borrow_mut().unwrap();
        state.strings.insert(
            c"x".into(),
            sys::ImportedStr::new(c"world".into(), sys::Trace::boundary(sys::Origin::Shell)),
        );
    }
    let redirects = vec![RedirectDef::here_doc(0, c"hi $x\n", false)];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let r = resolved.first().unwrap();
    let mut buf = [0u8; 16];
    let n = dup_of(r).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"hi $x\n");
}

/// The here-doc body is written to a memfd allocated **above** every export
/// target of the command, so `N<<word` never truncates the very descriptor it
/// feeds: the source of the fd-3 body sits above the highest target of the same
/// command list (LESSONS "redirect source fds must be allocated above the
/// command's highest target"; task #276 makes the target user-visible as `N`).
#[test]
fn numbered_here_doc_source_sits_above_the_export_targets() {
    let c = cell();
    let redirects = vec![
        RedirectDef::dup(5, 1),
        RedirectDef::here_doc(3, c"body\n", true),
    ];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let doc = resolved
        .iter()
        .find(|r| matches!(r, Redirect::Dup { export_to: 3, .. }))
        .unwrap();
    assert!(
        dup_of(doc).as_raw() > 5,
        "the source fd {} must be above the highest export target",
        dup_of(doc).as_raw()
    );
    let mut buf = [0u8; 16];
    let n = dup_of(doc).read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"body\n");
}

/// Task #325: the descriptor a here-string opens is **read-only**, exactly as
/// bash's here-string source is, so a write through it is refused `EBADF` and
/// the body survives. This is the pin that kills "the write silently succeeded"
/// (fdshell pre-#325 wrote over the body and left the shared offset at EOF, so
/// `cat <&3` printed nothing); the integration twin is
/// `tests/herestring.rs::here_string_source_refuses_writes_and_keeps_the_body`.
#[test]
fn here_string_source_refuses_writes() {
    let c = cell();
    let redirects = vec![RedirectDef::here_string(
        0,
        c"x",
        vec![Unquoted; 1],
        Vec::new(),
    )];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let src = dup_of(resolved.first().unwrap());
    let err = src.write_all(b"hi\n").unwrap_err();
    assert!(
        matches!(err, sys::SyscallError::EBADF(_)),
        "a write to a here-string source is refused: {err}"
    );
    let mut buf = [0u8; 16];
    let n = src.read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"x\n", "the body survives");
}

/// The here-doc twin (the `<<T` family of task #276): the same read-only source,
/// the same `EBADF`, the body verbatim (`here_doc_writes_body_verbatim_without_newline`
/// is the shape). Integration twin:
/// `tests/heredoc.rs::heredoc_source_refuses_writes_and_keeps_the_body`.
#[test]
fn here_doc_source_refuses_writes() {
    let c = cell();
    let redirects = vec![RedirectDef::here_doc(0, c"ab\n", true)];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let src = dup_of(resolved.first().unwrap());
    let err = src.write_all(b"zz\n").unwrap_err();
    assert!(
        matches!(err, sys::SyscallError::EBADF(_)),
        "a write to a here-doc source is refused: {err}"
    );
    let mut buf = [0u8; 16];
    let n = src.read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"ab\n", "the body survives");
}

/// The unprefixed form keeps its fd-0 target, and its source is a descriptor
/// above it (the same rule the `N<<word` form relies on).
#[test]
fn here_doc_source_is_above_its_zero_target() {
    let c = cell();
    let resolved =
        resolve_redirects(&[RedirectDef::here_doc(0, c"x\n", true)], &[], &[], &c).unwrap();
    let doc = resolved.first().unwrap();
    assert!(dup_of(doc).as_raw() > 0);
}

/// A pid + counter scratch dir (the old `fdshell_resolve_<tag>_<pid>` files
/// live inside it now); returns the path plus the guard — bind both.
fn temp_path(tag: &str) -> (String, Scratch) {
    let guard = scratch(&format!("resolve-{tag}"));
    (guard.join("f").to_str().unwrap().to_string(), guard)
}

fn cstr(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

/// Open `path` as a fresh regular file: the shared-offset pins below measure
/// its bytes after the resolved fds have written through it.
fn open_file(path: &str) -> LocalFd {
    let name = sys::ExportedCStr::from(cstr(path));
    sys::openat2::open(
        &name,
        sys::fcntl::O_RDWR + sys::fcntl::O_CREAT + sys::fcntl::O_TRUNC,
    )
    .unwrap()
}

/// One plain entry of the open pass's outcome (the words these tests write are
/// ordinary paths, so the pass pre-opens them and no entry carries the magic
/// flag; the dev_fd rows below construct their entries as the open pass would:
/// the flag, and no fd — the magic def's open belongs to the resolver, task
/// #482).
fn opened_target(path: &str) -> OpenedTarget {
    OpenedTarget::file(Some(open_file(path)), None)
}

fn pair_of(resolved: &[Redirect], first: i32, second: i32) -> (LocalFd, LocalFd) {
    assert_eq!(resolved.len(), 2, "one def, two targets");
    let (a, b) = (resolved.first().unwrap(), resolved.get(1).unwrap());
    assert!(
        matches!(a, Redirect::Dup { export_to, .. } if export_to == &first),
        "the pair's first target is fd {first}"
    );
    assert!(
        matches!(b, Redirect::Dup { export_to, .. } if export_to == &second),
        "the pair's second target is fd {second}"
    );
    (
        dup_of(a).try_clone().unwrap(),
        dup_of(b).try_clone().unwrap(),
    )
}

/// The `&>` family's def resolves to a **pair**: fd 1 first, then fd 2, both
/// fed by clones of the *same* pre-opened fd — one open, one file description,
/// so the fd-2 write appends after the fd-1 write (bash's `> f 2>&1`; task #251
/// replaces the old two-open behavior, where fd 2 landed at offset 0).
#[test]
fn combined_path_def_resolves_to_a_pair_from_one_open() {
    let c = cell();
    let (path, _scratch) = temp_path("combined_pair");
    let src = vec![opened_target(&path)];
    let redirects = vec![RedirectDef::combined(
        RedirectDirection::Write,
        RedirectSource::path(cstr(&path), Vec::new()),
    )];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    // The adopted fd and its pair land exactly on the floor and the next
    // free fd above it (max_target + 1 is below the shell floor).
    assert_eq!(dup_of(resolved.first().unwrap()).as_raw(), MIN_SHELL_FD);
    assert_eq!(dup_of(resolved.get(1).unwrap()).as_raw(), MIN_SHELL_FD + 1);
    let (fd1, fd2) = pair_of(&resolved, 1, 2);
    assert!(
        fd1.as_raw() >= 3 && fd2.as_raw() >= 3,
        "both clones sit above every target of the command"
    );
    assert_ne!(fd1.as_raw(), fd2.as_raw(), "two distinct descriptors");
    fd1.write_all(b"hi\n").unwrap();
    fd2.write_all(b"e\n").unwrap();
    drop((fd1, fd2));
    drop(resolved);
    let body = std::fs::read_to_string(&path).unwrap();
    assert_eq!(body, "hi\ne\n", "one description: the offsets are shared");
}

/// `&> %var` shares the fd variable's description the same way: one operator,
/// one description, two targets. fdshell has no bash counterpart for this form,
/// so the sharing is pinned here to make any future change deliberate.
#[test]
fn combined_var_def_resolves_to_a_pair_from_one_table_fd() {
    let c = cell();
    let (path, _scratch) = temp_path("combined_var_pair");
    {
        let mut state = c.borrow_mut().unwrap();
        state.fds.insert(
            c"log".into(),
            crate::state::FdVar {
                fd: open_file(&path),
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }
    let redirects = vec![RedirectDef::combined(
        RedirectDirection::Append,
        RedirectSource::Var(c"log".into()),
    )];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    // The var adoption and its pair land exactly on the floor and the next
    // free fd above it.
    assert_eq!(dup_of(resolved.first().unwrap()).as_raw(), MIN_SHELL_FD);
    assert_eq!(dup_of(resolved.get(1).unwrap()).as_raw(), MIN_SHELL_FD + 1);
    let (fd1, fd2) = pair_of(&resolved, 1, 2);
    assert!(fd1.as_raw() >= 3 && fd2.as_raw() >= 3);
    fd1.write_all(b"hi\n").unwrap();
    fd2.write_all(b"e\n").unwrap();
    drop((fd1, fd2));
    drop(resolved);
    let body = std::fs::read_to_string(&path).unwrap();
    assert_eq!(body, "hi\ne\n");
}

/// The pair is only the `&>` family's: every other source arm yields exactly
/// one `Redirect`, so `> f 2> f` (two defs) keeps two independent opens — the
/// fd-2 open truncates at offset 0 and overwrites fd 1's bytes, bash included.
#[test]
fn two_path_defs_keep_two_independent_opens() {
    let c = cell();
    let (path, _scratch) = temp_path("two_opens");
    let src = vec![opened_target(&path), opened_target(&path)];
    let redirects = vec![
        RedirectDef::write_path(1, cstr(&path)),
        RedirectDef::write_path(2, cstr(&path)),
    ];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    assert_eq!(resolved.len(), 2, "two defs, two opens, no pair");
    let (fd1, fd2) = pair_of(&resolved, 1, 2);
    fd1.write_all(b"hi\n").unwrap();
    fd2.write_all(b"e\n").unwrap();
    drop((fd1, fd2));
    drop(resolved);
    let body = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        body, "e\n\n",
        "fd 2's open starts at offset 0 and overwrites fd 1"
    );
}

/// `cmd > f 2>&1`: the `Dup(1)` source resolves against the fd state the
/// **preceding** def leaves, so fd 2 gets a second descriptor for the fd 1
/// entry's open file description — one description, one offset, and the fd-2
/// write follows the fd-1 write (bash's `hi\ne\n`, where resolving the process
/// fd sent fd 2 to the terminal; task #337). The integration twins are
/// `tests/redirect.rs::stderr_dup_after_a_write_redirect_lands_on_the_file`
/// and `combined_redirect_shares_one_file_description`.
#[test]
fn dup_after_a_path_def_shares_the_preceding_def_s_description() {
    let c = cell();
    let (path, _scratch) = temp_path("dup_after_path");
    let src = vec![opened_target(&path)];
    let redirects = vec![
        RedirectDef::write_path(1, cstr(&path)),
        RedirectDef::dup(2, 1),
    ];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    let (fd1, fd2) = pair_of(&resolved, 1, 2);
    fd1.write_all(b"hi\n").unwrap();
    fd2.write_all(b"e\n").unwrap();
    drop((fd1, fd2));
    drop(resolved);
    let body = std::fs::read_to_string(&path).unwrap();
    assert_eq!(body, "hi\ne\n", "the two descriptors share one offset");
}

/// The reverse walk of the table, with **two** defs on the source fd
/// (`cmd > a > b 2>&1`): the winner of fd 1 is the **last** entry, so the
/// `Dup(1)` shares **b**'s description and `a` — the superseded def's file —
/// takes nothing (bash 5.3.9: `a` empty, `b` = `hi\ne\n`). A forward walk
/// answers with the first entry: fd 2 lands on `a`, giving `a` = `e\n` and
/// `b` = `hi\n`. This is the killer of the `.rev()` in
/// `redirect/resolve/table.rs::latest` (plan Verification 8); the integration
/// twin is
/// `tests/redirect.rs::stderr_dup_after_duplicate_write_redirects_lands_on_the_last_file`.
#[test]
fn dup_shares_the_last_def_s_description_when_two_defs_target_one_fd() {
    let c = cell();
    let (a, _sa) = temp_path("dup_last_of_two_a");
    let (b, _sb) = temp_path("dup_last_of_two_b");
    // The consumer's pre-open pass runs in the same source order, so the fd
    // sequence is `a` first, then `b`.
    let src = vec![opened_target(&a), opened_target(&b)];
    let redirects = vec![
        RedirectDef::write_path(1, cstr(&a)),
        RedirectDef::write_path(1, cstr(&b)),
        RedirectDef::dup(2, 1),
    ];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    assert_eq!(resolved.len(), 3, "three defs, three entries, no pair");
    let fd_b = dup_of(resolved.get(1).unwrap()).try_clone().unwrap();
    let fd2 = dup_of(resolved.get(2).unwrap()).try_clone().unwrap();
    fd_b.write_all(b"hi\n").unwrap();
    fd2.write_all(b"e\n").unwrap();
    drop((fd_b, fd2));
    drop(resolved);
    assert_eq!(
        std::fs::read_to_string(&b).unwrap(),
        "hi\ne\n",
        "fd 2 shares the winning def's description and its offset"
    );
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        "",
        "the superseded def's file is created and stays empty"
    );
}

/// The chain, at resolve granularity: **two** dups from one fd
/// (`cmd > f 2>&1 3>&1`) both resolve through the path def's own entry, so fd
/// 2 and fd 3 are separate clones of that one open file description — three
/// distinct descriptors, one offset, and the writes land in write order (the
/// `combined_path_def_resolves_to_a_pair_from_one_open` idiom, extended to the
/// chain). Every clone sits at or above `min_fd` = max target + 1 = 4, so the
/// re-home rule holds through the whole chain. A dup resolved against the
/// **process** fd 1 sends its write to the test harness's stdout and the file
/// loses that line. The integration twin is
/// `tests/redirect.rs::dup_chain_after_a_write_redirect_shares_the_file_description`.
#[test]
fn dup_chain_shares_one_def_s_description_through_both_clones() {
    let c = cell();
    let (path, _scratch) = temp_path("dup_chain");
    let src = vec![opened_target(&path)];
    let redirects = vec![
        RedirectDef::write_path(1, cstr(&path)),
        RedirectDef::dup(2, 1),
        RedirectDef::dup(3, 1),
    ];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    assert_eq!(resolved.len(), 3, "three defs, three entries, no pair");
    let (fd1, fd2, fd3) = (
        dup_of(resolved.first().unwrap()).try_clone().unwrap(),
        dup_of(resolved.get(1).unwrap()).try_clone().unwrap(),
        dup_of(resolved.get(2).unwrap()).try_clone().unwrap(),
    );
    assert!(
        fd1.as_raw() >= 4 && fd2.as_raw() >= 4 && fd3.as_raw() >= 4,
        "every clone sits above every target of the command"
    );
    assert_ne!(fd2.as_raw(), fd3.as_raw(), "two separate clones");
    fd1.write_all(b"one\n").unwrap();
    fd2.write_all(b"two\n").unwrap();
    fd3.write_all(b"three\n").unwrap();
    drop((fd1, fd2, fd3));
    drop(resolved);
    let body = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        body, "one\ntwo\nthree\n",
        "one description: the writes follow each other"
    );
}

/// `echo x 1>&- 2>&1`: the `Close` entry for fd 1 means the fd will be gone
/// when the `Dup` is exported, so the def fails as a dup of an unopen fd —
/// bash's `1: Bad file descriptor`, rc 1. The frame is the one the `>&N` arm
/// already produces (no new variant). Integration twin:
/// `tests/redirect.rs::dup_from_a_fd_the_command_closed_fails`.
#[test]
fn dup_after_a_close_def_reports_the_fd_as_not_open() {
    let c = cell();
    let redirects = vec![RedirectDef::close(1), RedirectDef::dup(2, 1)];
    let report = resolve_redirects(&redirects, &[], &[], &c).err().unwrap();
    assert!(matches!(
        report.current_context(),
        OpenRedirectError::FdNotOpen { n: 1 }
    ));
}

/// Task **#363**'s reported shape — `cat 3<<T <&3`: the `<&N` source resolves
/// against the fd state the command's **own** earlier redirections left, and a
/// here-doc def is such an entry (its entry is the body's memfd,
/// `here.rs::one`). Closing **process** fd 3 first — the
/// `dup_clone_of_a_process_fd_sits_above_every_target` idiom, so only the built
/// table can answer — is what makes this a kill: the pre-#337 resolver read the
/// caller's fd table here and bailed `fd 3 is not open; >&3 has nothing to
/// duplicate`, where bash prints the body. Integration twin:
/// `tests/heredoc.rs::numbered_heredoc_known_divergences`.
#[test]
fn dup_after_a_here_doc_def_reads_that_def_s_body() {
    let c = cell();
    let _ = sys::dup::close(3);
    let redirects = vec![
        RedirectDef::here_doc(3, c"body\n", true),
        RedirectDef::dup(0, 3),
    ];
    let resolved = resolve_redirects(&redirects, &[], &[], &c).unwrap();
    let mut buf = [0u8; 16];
    let n = dup_of(resolved.get(1).unwrap()).read(&mut buf).unwrap();
    assert_eq!(
        buf.get(..n).unwrap(),
        b"body\n",
        "the dup reads the def's body"
    );
}

/// A fd the command never redirected still dups the **process** fd, and the
/// clone sits above every target: closing fd 2 leaves a hole, and a source
/// landing on the fd-2 target makes the export a `dup2` no-op whose `Drop`
/// closes the target the def just installed (the
/// `combined_def_target_folds_into_the_source_minimum` trick, in the
/// resolve-then-export form: the write below happens after `resolved` drops).
#[test]
fn dup_clone_of_a_process_fd_sits_above_every_target() {
    let c = cell();
    let (path, _scratch) = temp_path("dup_clone_min_fd");
    let _ = sys::dup::close(2);
    let src = vec![opened_target(&path)];
    let redirects = vec![
        RedirectDef::write_path(1, cstr(&path)),
        RedirectDef::dup(2, 1),
    ];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    for r in &resolved {
        r.export().unwrap();
    }
    drop(resolved);
    // The write is the observable: fd 2 is the file, and it survived the drop.
    let fd2 = sys::ImportedFd::from_number(2).unwrap();
    fd2.write_all(b"x").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "x");
    // Give the harness a stderr again so a failure below is reportable.
    sys::openat2::open(c"/dev/null", sys::fcntl::O_RDWR)
        .unwrap()
        .export_to(2)
        .unwrap();
}

/// The pipeline child seeds the table with the pipe ends it installed for the
/// stage (`pipeline/child.rs`), because bash applies a stage's redirections on
/// top of them: a `2>&1` dup's the **pipe**, so a write through the resolved
/// fd arrives at the pipe's read end (the description-identity proof;
/// integration twin
/// `tests/redirect.rs::stderr_dup_after_a_write_redirect_in_a_pipeline_stage`).
#[test]
fn dup_from_a_seed_entry_shares_the_seed_s_description() {
    let c = cell();
    let (read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let seed = vec![Redirect::new(1, write_end.try_clone().unwrap())];
    let resolved = resolve_redirects(&[RedirectDef::dup(2, 1)], &[], &seed, &c).unwrap();
    let fd2 = dup_of(resolved.first().unwrap());
    fd2.write_all(b"e\n").unwrap();
    let mut buf = [0u8; 8];
    let n = read_end.read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"e\n", "the write reached the pipe");
}

/// The seed is **older** than every def: a def that targets fd 1 wins over the
/// seed's entry, so `> f 2>&1` in a pipeline stage lands fd 2 on `f` and not on
/// the pipe (the order the table walk encodes: the built prefix first, then the
/// seed). Asserted through `resolve_redirects`, never through a copy of the
/// walk. Integration twin, for the same precedence at the magic-path arm:
/// `tests/redirect.rs::dev_fd_target_is_a_fresh_open_of_the_file_that_fd_points_at`.
#[test]
fn seed_entries_are_older_than_every_def() {
    let c = cell();
    let (path, _scratch) = temp_path("seed_order");
    let (_read_end, write_end) = sys::pipe::pipe2(0).unwrap();
    let seed = vec![Redirect::new(1, write_end.try_clone().unwrap())];
    let src = vec![opened_target(&path)];
    let redirects = vec![
        RedirectDef::write_path(1, cstr(&path)),
        RedirectDef::dup(2, 1),
    ];
    let resolved = resolve_redirects(&redirects, &src, &seed, &c).unwrap();
    let fd2 = dup_of(resolved.get(1).unwrap());
    assert_eq!(
        std::fs::read_link(format!("/proc/self/fd/{}", fd2.as_raw())).unwrap(),
        std::path::Path::new(&path),
        "the def's fd 1 wins over the seed's pipe end"
    );
}

/// A `/dev/fd/<n>` target is a **fresh `open()`** of the file the fd points at,
/// run at resolve time: bash's `>` flags truncate, and the new descriptor starts
/// at offset 0 while the fd it names keeps its own offset. The seed plays the
/// role of the preceding def here (the fd state the command already installed);
/// the integration twin walks the def route.
///
/// The bytes prove both halves: after the seed's fd writes `abcdef` (offset 6),
/// the magic def's fd writes `e\n` at **0** (a truncating fresh description), and
/// the seed's next write lands at 6, leaving the hole the truncation opened.
/// A `dup` of the seed's fd — what fdshell did before task #337, when the parse
/// layer turned the word into a dup — would append and give `abcdefe\nxy`.
#[test]
fn dev_fd_target_is_a_fresh_open_of_the_named_fd_s_file() {
    let c = cell();
    let (path, _scratch) = temp_path("magic_open");
    let seed_fd = open_file(&path);
    seed_fd.write_all(b"abcdef").unwrap();
    let seed = vec![Redirect::new(1, seed_fd.try_clone().unwrap())];
    // The open pass flagged the final name and opened nothing (this test's word
    // is already canonical): the def's open — the truncating one — is the
    // resolver's own, judged at the def's point in the walk (task #482).
    let opened = vec![OpenedTarget::file(None, Some(("/dev/fd/", 1)))];
    let redirects = vec![RedirectDef::write_path(2, cstr("/dev/fd/1"))];
    let resolved = resolve_redirects(&redirects, &opened, &seed, &c).unwrap();
    // The magic def's local clone lands exactly on the anti-clobber floor.
    assert_eq!(dup_of(resolved.first().unwrap()).as_raw(), MIN_SHELL_FD);
    let fd2 = dup_of(resolved.first().unwrap());
    fd2.write_all(b"e\n").unwrap();
    seed_fd.write_all(b"xy").unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes, b"e\n\0\0\0\0xy", "two descriptions, offsets 0 and 6");
}

/// The same lookup as `dup_after_a_close_def_reports_the_fd_as_not_open`, at the
/// magic arm: a preceding `1>&-` leaves no fd, and the kernel has no
/// `/dev/fd/1` entry for a closed descriptor, so the def fails on the open (bash
/// `2> /dev/fd/1: No such file or directory`, rc 1). Integration twin:
/// `tests/redirect.rs::dev_fd_target_after_a_closed_fd_fails`.
#[test]
fn dev_fd_target_after_a_close_def_fails_the_open() {
    let c = cell();
    // The pass flagged the canonical word and opened nothing (task #482); the
    // def fails on the resolver's own open, which the walk runs at the def's
    // point: the `Close` entry leaves no fd and the kernel has no
    // `/dev/fd/1` entry for a closed descriptor.
    let opened = vec![OpenedTarget::file(None, Some(("/dev/fd/", 1)))];
    let redirects = vec![
        RedirectDef::close(1),
        RedirectDef::write_path(2, cstr("/dev/fd/1")),
    ];
    let report = resolve_redirects(&redirects, &opened, &[], &c)
        .err()
        .unwrap();
    assert!(matches!(report.current_context(), OpenRedirectError::Open));
}

/// The **named** open of the magic arm (task #462): a `/dev/fd/<n>` def whose
/// `<n>` the process has just closed, with **no** preceding def — the table
/// answers `Some(n)`, the word is built, and the kernel has no entry for the
/// closed descriptor, so the open fails `ENOENT` under a frame that names it
/// (bash 5.3.20: `2> /dev/fd/7: No such file or directory`). The `Close`-entry
/// twin above stays the unnamed `Open`: there the word is never built.
#[test]
fn a_magic_open_failure_names_its_word() {
    let c = cell();
    let (path, _scratch) = temp_path("magic_named");
    let fd = open_file(&path);
    let n = fd.as_raw();
    drop(fd);
    let word = format!("/dev/fd/{n}");
    let opened = vec![OpenedTarget::file(None, Some(("/dev/fd/", n)))];
    let redirects = vec![RedirectDef::write_path(2, cstr(&word))];
    let report = resolve_redirects(&redirects, &opened, &[], &c)
        .err()
        .unwrap();
    assert!(
        matches!(
            report.current_context(),
            OpenRedirectError::OpenTarget { name } if name.eq_bytes(word.as_bytes())
        ),
        "the magic open names its word: {:?}",
        report.current_context()
    );
}

/// The task's shape at the unit level (R2, task #482): a path def, then a
/// magic def naming the fd that def leaves. The pass hands the ordinary word's
/// entry **with** its pre-open and the magic word's entry **without** an fd —
/// the def's open is the resolver's, and the table answers it, so the def
/// succeeds and its fresh description lands on the first def's file. This is
/// the killer for the new pass→resolver contract (a resolver that adopted the
/// fd-less entry, or answered the word from the process table instead, fails
/// here). The integration twins are the rows of
/// `tests/redirect.rs::dev_fd_target_names_an_fd_an_earlier_def_opens`.
#[test]
fn a_magic_def_opens_through_the_fd_an_earlier_def_left() {
    let c = cell();
    let (path, _scratch) = temp_path("magic_through_earlier");
    let magic_entry = OpenedTarget::file(None, Some(("/dev/fd/", 3)));
    let src = vec![opened_target(&path), magic_entry];
    let redirects = vec![
        RedirectDef::write_path(3, cstr(&path)),
        RedirectDef::write_path(2, cstr("/dev/fd/3")),
    ];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    assert_eq!(resolved.len(), 2, "one entry per def, zipped in order");
    // The first def's adoption lands on the floor; the magic def's local
    // clone lands on the next free fd above it.
    assert_eq!(dup_of(resolved.first().unwrap()).as_raw(), MIN_SHELL_FD);
    assert_eq!(dup_of(resolved.get(1).unwrap()).as_raw(), MIN_SHELL_FD + 1);
    let fd2 = dup_of(resolved.get(1).unwrap());
    fd2.write_all(b"e\n").unwrap();
    drop(resolved);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "e\n",
        "the magic def's open went through the table's answer for fd 3"
    );
}

fn noclobber_cell() -> ForkCell<ShellState> {
    let c = cell();
    c.borrow_mut().unwrap().options |= crate::options::NOCLOBBER;
    c
}

/// `noclobber` on a magic word naming a **regular** file: the resolver's
/// stripped-flag open succeeds, but the opened fd's `fstat` refuses with the
/// magic word named — the #482-family row the stat gate used to lose to the
/// pipe (task #846). The file keeps its bytes.
#[test]
fn noclobber_magic_word_naming_a_regular_file_refuses() {
    let (path, _scratch) = temp_path("noclobber_magic_regular");
    let backed = open_file(&path);
    backed.write_all(b"keep").unwrap();
    let word = format!("/dev/fd/{}", backed.as_raw());
    let opened = vec![OpenedTarget::file(
        None,
        Some(("/dev/fd/", backed.as_raw())),
    )];
    let redirects = vec![RedirectDef::write_path(2, cstr(&word))];
    let report = resolve_redirects(&redirects, &opened, &[], &noclobber_cell())
        .err()
        .unwrap();
    assert!(
        matches!(
            report.current_context(),
            OpenRedirectError::Noclobber { name } if name.eq_bytes(word.as_bytes())
        ),
        "the refusal names the magic word: {:?}",
        report.current_context()
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "keep",
        "the refusal happens before the write"
    );
}

/// `noclobber` on a magic word naming a **pipe** opens: the opened fd's
/// `fstat` is not regular, so the write goes through (bash rc 0, measured).
#[test]
fn noclobber_magic_word_naming_a_pipe_opens() {
    let (_rd, wr) = sys::pipe::pipe2(0).unwrap();
    let word = format!("/dev/fd/{}", wr.as_raw());
    let opened = vec![OpenedTarget::file(None, Some(("/dev/fd/", wr.as_raw())))];
    let redirects = vec![RedirectDef::write_path(2, cstr(&word))];
    let resolved = resolve_redirects(&redirects, &opened, &[], &noclobber_cell()).unwrap();
    dup_of(resolved.first().unwrap()).write_all(b"e\n").unwrap();
    drop(resolved);
    let mut buf = [0u8; 8];
    let n = _rd.read(&mut buf).unwrap();
    assert_eq!(buf.get(..n).unwrap(), b"e\n", "the write reached the pipe");
}

/// `noclobber` gates only a plain write at resolve too: a **read** magic word
/// naming a regular file opens under the option.
#[test]
fn noclobber_read_magic_word_naming_a_regular_file_opens() {
    let (path, _scratch) = temp_path("noclobber_magic_read");
    let backed = open_file(&path);
    let word = format!("/dev/fd/{}", backed.as_raw());
    let opened = vec![OpenedTarget::file(
        None,
        Some(("/dev/fd/", backed.as_raw())),
    )];
    let mut def = RedirectDef::write_path(0, cstr(&word));
    def.direction = RedirectDirection::Read;
    let resolved = resolve_redirects(&[def], &opened, &[], &noclobber_cell()).unwrap();
    assert_eq!(resolved.len(), 1);
}

/// Without `noclobber`, a magic word naming a regular file opens (the
/// stripped-flag classification is gated on the option, not the direction
/// alone).
#[test]
fn magic_word_naming_a_regular_file_opens_without_noclobber() {
    let (path, _scratch) = temp_path("magic_regular_no_noclobber");
    let backed = open_file(&path);
    backed.write_all(b"keep").unwrap();
    let word = format!("/dev/fd/{}", backed.as_raw());
    let opened = vec![OpenedTarget::file(
        None,
        Some(("/dev/fd/", backed.as_raw())),
    )];
    let redirects = vec![RedirectDef::write_path(2, cstr(&word))];
    let resolved = resolve_redirects(&redirects, &opened, &[], &cell()).unwrap();
    dup_of(resolved.first().unwrap()).write_all(b"new").unwrap();
}

/// A `&`-word classified as a file carries the `noclobber` gate into the
/// magic arm too — and only for a plain write: a **read** DupWord magic
/// word naming a regular file opens under the option.
#[test]
fn noclobber_dup_word_read_magic_naming_a_regular_file_opens() {
    let (path, _scratch) = temp_path("noclobber_dupword_read");
    let backed = open_file(&path);
    let word = format!("/dev/fd/{}", backed.as_raw());
    let opened = vec![OpenedTarget::file(
        None,
        Some(("/dev/fd/", backed.as_raw())),
    )];
    let def = RedirectDef {
        export_to: 0,
        extra_to: None,
        direction: RedirectDirection::Read,
        source: RedirectSource::dup_word(cstr(&word), Vec::new(), Vec::new(), false, false),
    };
    let resolved = resolve_redirects(&[def], &opened, &[], &noclobber_cell()).unwrap();
    assert_eq!(resolved.len(), 1);
}

/// A `&`-word classified as a file carries the `noclobber` flag into the
/// magic arm too: a regular-backed word refuses.
#[test]
fn noclobber_dup_word_magic_naming_a_regular_file_refuses() {
    let (path, _scratch) = temp_path("noclobber_dupword_magic");
    let backed = open_file(&path);
    backed.write_all(b"keep").unwrap();
    let opened = vec![OpenedTarget::file(
        None,
        Some(("/dev/fd/", backed.as_raw())),
    )];
    let redirects = vec![dup_word_def(2)];
    let report = resolve_redirects(&redirects, &opened, &[], &noclobber_cell())
        .err()
        .unwrap();
    assert!(
        matches!(
            report.current_context(),
            OpenRedirectError::Noclobber { .. }
        ),
        "the dup-word magic arm refuses a regular file: {:?}",
        report.current_context()
    );
}

/// Without `noclobber`, a DupWord magic word naming a regular file opens:
/// the gate is the option, not the write direction alone.
#[test]
fn dup_word_magic_naming_a_regular_file_opens_without_noclobber() {
    let (path, _scratch) = temp_path("dupword_magic_no_noclobber");
    let backed = open_file(&path);
    backed.write_all(b"keep").unwrap();
    let opened = vec![OpenedTarget::file(
        None,
        Some(("/dev/fd/", backed.as_raw())),
    )];
    let resolved = resolve_redirects(&[dup_word_def(2)], &opened, &[], &cell()).unwrap();
    dup_of(resolved.first().unwrap()).write_all(b"new").unwrap();
}

/// A magic def with `extra_to` feeds fd 2 from a **second clone of the same
/// source**: both clones land exactly on the floor and the next free fd
/// above it.
#[test]
fn a_magic_def_with_extra_to_feeds_its_pair_from_the_same_source() {
    let (path, _scratch) = temp_path("magic_pair");
    let seed_fd = open_file(&path);
    let seed = vec![Redirect::new(1, seed_fd.try_clone().unwrap())];
    let opened = vec![OpenedTarget::file(None, Some(("/dev/fd/", 1)))];
    let mut def = RedirectDef::write_path(2, cstr("/dev/fd/1"));
    def.extra_to = Some(3);
    let resolved = resolve_redirects(&[def], &opened, &seed, &cell()).unwrap();
    assert_eq!(resolved.len(), 2, "one def, two targets");
    assert_eq!(dup_of(resolved.first().unwrap()).as_raw(), MIN_SHELL_FD);
    assert_eq!(dup_of(resolved.get(1).unwrap()).as_raw(), MIN_SHELL_FD + 1);
}

/// The floor pin for the resolve pass: this command's highest target is fd 1, so
/// the anti-clobber minimum is `2` and the source clone sits at `MIN_SHELL_FD`
/// **only** because of the floor — every fd the shell allocates for itself stays
/// out of the range a script can name, so no `exec N>&-` in the command's own list
/// can close a source. Deleting the floor lands the clone on the lowest free fd
/// (below the floor) and fails this pin; the existing `>= 4` / `> 5` assertions are
/// true either way and are not the pin.
#[test]
fn resolved_source_lands_above_the_shell_fd_floor() {
    let c = cell();
    let (path, _scratch) = temp_path("floor_source");
    let src = vec![opened_target(&path)];
    let redirects = vec![RedirectDef::write_path(1, cstr(&path))];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    let source = dup_of(resolved.first().unwrap());
    assert!(
        source.as_raw() >= MIN_SHELL_FD,
        "the source clone sits at fd {}, inside the range a script can name",
        source.as_raw()
    );
    source.write_all(b"x").unwrap();
    drop(resolved);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "x");
}

/// A `&`-operator's operand word def (task #370): the resolver reads only the
/// def's `export_to` and the entry the open pass classified the word into.
fn dup_word_def(export_to: i32) -> RedirectDef {
    RedirectDef {
        export_to,
        extra_to: None,
        direction: RedirectDirection::Write,
        source: RedirectSource::dup_word(
            cstr("$(echo 1)"),
            vec![Unquoted],
            Vec::new(),
            false,
            true,
        ),
    }
}

/// The three answers at resolve granularity: `Dup(n)` dups the fd the
/// **preceding** defs left on `n` (`> f 2>&$(echo 1)` lands fd 2 on `f`'s open
/// file description), `Close` yields a close, and a `File` entry is an ordinary
/// path def whose fd the pass opened.
#[test]
fn a_dup_word_resolves_through_the_entry_the_open_pass_classified() {
    let c = cell();
    let (a, _sa) = temp_path("dup_word_a");
    let (b, _sb) = temp_path("dup_word_b");
    let redirects = vec![
        RedirectDef::write_path(1, cstr(&a)),
        dup_word_def(2),
        dup_word_def(3),
        dup_word_def(4),
    ];
    let src = vec![
        opened_target(&a),
        OpenedTarget::dup(1),
        OpenedTarget::close(),
        opened_target(&b),
    ];
    let resolved = resolve_redirects(&redirects, &src, &[], &c).unwrap();
    assert_eq!(resolved.len(), 4, "one entry per word-carrying def");
    // The adoption, the dup and the file adoption land exactly on the floor
    // and the next free fds above it, in def order.
    assert_eq!(dup_of(resolved.first().unwrap()).as_raw(), MIN_SHELL_FD);
    assert_eq!(dup_of(resolved.get(1).unwrap()).as_raw(), MIN_SHELL_FD + 1);
    assert_eq!(dup_of(resolved.get(3).unwrap()).as_raw(), MIN_SHELL_FD + 2);
    let fd2 = dup_of(resolved.get(1).unwrap()).try_clone().unwrap();
    fd2.write_all(b"e\n").unwrap();
    drop(fd2);
    assert!(matches!(
        resolved.get(2).unwrap(),
        Redirect::Close { export_to: 3 }
    ));
    let fd4 = dup_of(resolved.get(3).unwrap()).try_clone().unwrap();
    fd4.write_all(b"f\n").unwrap();
    drop((fd4, resolved));
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        "e\n",
        "the dup shares the write def's description"
    );
    assert_eq!(
        std::fs::read_to_string(&b).unwrap(),
        "f\n",
        "the file entry is the pass's own open"
    );
}
