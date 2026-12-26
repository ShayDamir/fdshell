#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use std::path::PathBuf;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::glob::{NoMatch, expand, matches, no_match};
use crate::mask::MaskBit;
use crate::mask::MaskBit::Unquoted;
use crate::options::{FAILGLOB, NOGLOB, NULLGLOB};
use crate::state::ShellState;
use testutil::Scratch;

/// A scratch dir with `a1 a2 b1 x .hidden file sub/{alpha,beta,gamma}` (the
/// single-char `x` exercises `?`); each test gets its own (unit-test cwd is
/// the package root `safe/fdshell/`, so patterns below are absolute). Returns
/// the path and the guard that removes it: bind the guard to a name
/// (`let (dir, _scratch) = …`), because a bare `let _ = …` drops at once and
/// deletes the dir mid-test.
fn scratch() -> (String, Scratch) {
    let guard = testutil::scratch("glob");
    std::fs::create_dir_all(guard.join("sub")).unwrap();
    for name in ["a1", "a2", "b1", "x", ".hidden", "file"] {
        std::fs::write(guard.join(name), b"").unwrap();
    }
    for name in ["alpha", "beta", "gamma"] {
        std::fs::write(guard.join("sub").join(name), b"").unwrap();
    }
    let path = String::from(guard.to_str().unwrap());
    (path, guard)
}

fn word(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

fn expand_to_bytes(cell: &ForkCell<ShellState>, w: &str) -> Vec<Vec<u8>> {
    expand(&word(w), &[], cell)
        .unwrap()
        .iter()
        .map(|s| s.as_bytes().unwrap().to_vec())
        .collect()
}

fn expand_to_bytes_masked(
    cell: &ForkCell<ShellState>,
    w: &ShortCStr,
    mask: &[MaskBit],
) -> Vec<Vec<u8>> {
    expand(w, mask, cell)
        .unwrap()
        .iter()
        .map(|s| s.as_bytes().unwrap().to_vec())
        .collect()
}

#[test]
fn star_matches_sorted_and_excludes_dots() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    let out = expand_to_bytes(&cell, &format!("{dir}/*"));
    assert_eq!(
        out,
        vec![
            format!("{dir}/a1").into_bytes(),
            format!("{dir}/a2").into_bytes(),
            format!("{dir}/b1").into_bytes(),
            format!("{dir}/file").into_bytes(),
            format!("{dir}/sub").into_bytes(),
            format!("{dir}/x").into_bytes(),
        ]
    );
}

#[test]
fn non_pattern_word_passes_through_fs_free() {
    let cell = ForkCell::new(ShellState::new());
    assert_eq!(expand_to_bytes(&cell, "plain"), vec![b"plain".to_vec()]);
    // The empty word is one empty word, never a pattern.
    assert_eq!(expand_to_bytes(&cell, ""), vec![Vec::<u8>::new()]);
}

#[test]
fn no_match_keeps_word_verbatim_by_default() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/zzz*")),
        vec![format!("{dir}/zzz*").into_bytes()]
    );
}

#[test]
fn noglob_passes_pattern_through_verbatim() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().options |= NOGLOB;
    let (dir, _scratch) = scratch();
    // A matching pattern is not expanded: the word passes through unchanged.
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/*")),
        vec![format!("{dir}/*").into_bytes()]
    );
    // Non-pattern words are unaffected by noglob.
    assert_eq!(expand_to_bytes(&cell, "plain"), vec![b"plain".to_vec()]);
}

/// The pure option-policy pin: the shared no-match decision over the option
/// bits, `failglob` checked before `nullglob` (bash's ordering — both set,
/// `failglob` wins). The two `expand` twins below are the CWD-rooted surface
/// of the same decision.
#[test]
fn no_match_policy_over_the_option_bits() {
    assert!(matches!(no_match(0), NoMatch::Literal));
    assert!(matches!(no_match(NOGLOB), NoMatch::Literal));
    assert!(matches!(no_match(NULLGLOB), NoMatch::Delete));
    assert!(matches!(no_match(FAILGLOB), NoMatch::Error));
    assert!(matches!(no_match(FAILGLOB | NULLGLOB), NoMatch::Error));
}

#[test]
fn no_match_disappears_with_nullglob() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().options |= NULLGLOB;
    let (dir, _scratch) = scratch();
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/zzz*")),
        Vec::<Vec<u8>>::new()
    );
    // Matches are unaffected by nullglob.
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/a*")),
        vec![
            format!("{dir}/a1").into_bytes(),
            format!("{dir}/a2").into_bytes()
        ]
    );
}

#[test]
fn no_match_errors_with_failglob() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().options |= FAILGLOB;
    let (dir, _scratch) = scratch();
    // failglob errors on a pattern with no matches (the `GlobNoMatch` arm).
    let report = expand(&word(&format!("{dir}/zzz*")), &[], &cell)
        .err()
        .unwrap();
    assert!(matches!(
        report.current_context(),
        ResolveError::GlobNoMatch { .. }
    ));
    // failglob wins over nullglob: it still errors, not empties.
    cell.borrow_mut().unwrap().options |= NULLGLOB;
    assert!(expand(&word(&format!("{dir}/zzz*")), &[], &cell).is_err());
    // A matching pattern is unaffected by failglob.
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/a*")),
        vec![
            format!("{dir}/a1").into_bytes(),
            format!("{dir}/a2").into_bytes()
        ]
    );
}

#[test]
fn question_matches_one_char_but_not_dots() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    // `?` matches the single-char `x`, never `.`/`..`/`.hidden` (FNM_PERIOD).
    let names = expand_to_bytes(&cell, &format!("{dir}/?"));
    assert_eq!(names, vec![format!("{dir}/x").into_bytes()]);
    assert!(!names.iter().any(|n| n.last() == Some(&b'.')));
}

#[test]
fn dot_leading_patterns_match_dot_entries() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    // `.*` (a component whose first byte is a literal `.`) matches the real
    // dotfiles only — bash never lists `.`/`..` for any pattern.
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/.*")),
        vec![format!("{dir}/.hidden").into_bytes()]
    );
    // `.?` cannot match `..` (the walk never lists it): no match, verbatim.
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/.?")),
        vec![format!("{dir}/.?").into_bytes()]
    );
    // A bare `*` never lists `.`/`..`.
    assert!(
        !expand_to_bytes(&cell, &format!("{dir}/*"))
            .iter()
            .any(|n| n.ends_with(b"/.") || n.ends_with(b"/.."))
    );
}

#[test]
fn trailing_slash_yields_directories_only() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/*/")),
        vec![format!("{dir}/sub/").into_bytes()]
    );
    // `file` is not a directory: no match, verbatim word (no nullglob).
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/file/")),
        vec![format!("{dir}/file/").into_bytes()]
    );
}

#[test]
fn nested_pattern_walks_intermediate_components() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/sub/*")),
        vec![
            format!("{dir}/sub/alpha").into_bytes(),
            format!("{dir}/sub/beta").into_bytes(),
            format!("{dir}/sub/gamma").into_bytes(),
        ]
    );
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/*/gamma")),
        vec![format!("{dir}/sub/gamma").into_bytes()]
    );
}

/// POSIX #4.1: the token text `a\*` has no pattern byte (the `\` skip shields
/// the star), and the substituted word `a*` with the escaped byte mask-
/// protected is not a pattern either — both pass through without the FS.
#[test]
fn escaped_star_word_is_not_a_pattern() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    std::fs::write(format!("{dir}/ax"), b"").unwrap();
    // The token text keeps the pair.
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/a\\*")),
        vec![format!("{dir}/a\\*").into_bytes()]
    );
    // The substituted word: the `*` is mask-protected, so it never globs the
    // `ax` file.
    let w = word(&format!("{dir}/a*"));
    // Bytes: the dir, then `/`, `a`, `*` — only the `*` is mask-protected.
    let mut mask = vec![Unquoted; dir.len() + 3];
    *mask.get_mut(dir.len() + 2).unwrap() = MaskBit::Quoted;
    assert_eq!(
        expand_to_bytes_masked(&cell, &w, &mask),
        vec![format!("{dir}/a*").into_bytes()]
    );
}

/// Strict's glob base: a relative pattern walks from the pinned dirfd, not
/// from the process CWD (the unit-test cwd is the package root `safe/fdshell/`,
/// which no test may be asked to keep clean), so the `%CWD` fd is what a
/// strict redirect target is globbed in.
#[test]
fn relative_pattern_walks_from_the_base_fd() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    let base = sys::openat2::open(
        CString::new(dir.as_str()).unwrap().as_c_str(),
        sys::fcntl::O_DIRECTORY,
    )
    .unwrap();
    let names = matches(&word("a*"), &[], &cell, Some(&base))
        .unwrap()
        .iter()
        .map(|s| s.as_bytes().unwrap().to_vec())
        .collect::<Vec<_>>();
    assert_eq!(names, vec![b"a1".to_vec(), b"a2".to_vec()]);
    // No base: the same pattern is CWD-rooted and finds nothing — pinned in
    // the test's **own** empty scratch dir (an empty one: the two arms must
    // keep answering differently), never in the package dir it starts in,
    // where a killed test's leaked `a*` file reddened this arm (task #465).
    // The dir is allocated exclusively (testutil's counter-bump `create_dir`
    // loop, LESSONS Corollary 2), so a killed run's leak is never inherited;
    // safe because nextest runs each test in its own process (never `cargo test`).
    let empty = testutil::scratch("glob");
    std::env::set_current_dir(&empty.0).unwrap();
    assert!(matches(&word("a*"), &[], &cell, None).unwrap().is_empty());
}

/// The base-rooted walk is the strict walk: it carries `RESOLVE_NO_SYMLINKS`,
/// so a symlinked component drops its branch (silent, bash-shaped). The
/// CWD-rooted walk (base `None`) carries no resolve flag and follows the link
/// — the two arms must keep answering differently (the LESSONS divergence
/// shape).
#[test]
fn base_rooted_walk_rejects_a_symlinked_component() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    // `slink` is the only entry `sl*` matches, so the pattern's middle
    // component is exactly the symlink (a pattern component, walked through
    // the listing — the real `sub` does not match `sl*`).
    std::os::unix::fs::symlink("sub", format!("{dir}/slink")).unwrap();
    let base = sys::openat2::open(
        CString::new(dir.as_str()).unwrap().as_c_str(),
        sys::fcntl::O_DIRECTORY,
    )
    .unwrap();
    // Base-rooted: the symlinked middle component drops its branch — no match.
    let names = matches(&word("sl*/a*"), &[], &cell, Some(&base))
        .unwrap()
        .iter()
        .map(|s| s.as_bytes().unwrap().to_vec())
        .collect::<Vec<_>>();
    assert!(
        names.is_empty(),
        "the symlinked branch must drop: {names:?}"
    );
    // CWD-rooted at the same scratch: the walk follows the link and matches.
    std::env::set_current_dir(&dir).unwrap();
    let names = matches(&word("sl*/a*"), &[], &cell, None)
        .unwrap()
        .iter()
        .map(|s| s.as_bytes().unwrap().to_vec())
        .collect::<Vec<_>>();
    assert_eq!(names, vec![b"slink/alpha".to_vec()]);
}

/// The strict flag reaches the **literal** component walk too: `slink/a*` has
/// no pattern byte in `slink`, so the walk resolves it with its own
/// `openat2` — which must carry the base's `RESOLVE_NO_SYMLINKS` (task #737).
/// A helper that built its own flag-free `OpenHow` would follow the link and
/// answer `slink/alpha`; the strict arm must be empty, and the CWD arm must
/// keep answering the match (the two arms answer differently).
#[test]
fn base_rooted_walk_rejects_a_symlinked_literal_component() {
    let cell = ForkCell::new(ShellState::new());
    let (dir, _scratch) = scratch();
    std::os::unix::fs::symlink("sub", format!("{dir}/slink")).unwrap();
    let base = sys::openat2::open(
        CString::new(dir.as_str()).unwrap().as_c_str(),
        sys::fcntl::O_DIRECTORY,
    )
    .unwrap();
    // Base-rooted: the symlinked literal component drops its branch — no match.
    let names = matches(&word("slink/a*"), &[], &cell, Some(&base))
        .unwrap()
        .iter()
        .map(|s| s.as_bytes().unwrap().to_vec())
        .collect::<Vec<_>>();
    assert!(
        names.is_empty(),
        "the symlinked literal branch must drop: {names:?}"
    );
    // CWD-rooted at the same scratch: the walk follows the link and matches.
    std::env::set_current_dir(&dir).unwrap();
    let names = matches(&word("slink/a*"), &[], &cell, None)
        .unwrap()
        .iter()
        .map(|s| s.as_bytes().unwrap().to_vec())
        .collect::<Vec<_>>();
    assert_eq!(names, vec![b"slink/alpha".to_vec()]);
}

/// The leak this file had (task #255): a scratch dir named `fdshell-glob-{pid}-{counter}`
/// outlives its process, and a later suite run with a recycled pid inherits it with
/// another test's files in it. The guard removes the dir on drop, so the naming is
/// collision-free — pinned here on the normal path, and by every failing test's unwind.
#[test]
fn scratch_dir_is_removed_on_drop() {
    let (dir, scratch) = scratch();
    assert!(PathBuf::from(&dir).exists());
    drop(scratch);
    assert!(!PathBuf::from(&dir).exists());
}

/// Multi-batch listing: 200 zero-padded names plus non-matching entries
/// exceed one 4 KiB `getdents64` pass, so the walk must advance past the
/// first `DirBatch` — a selective pattern returns exactly its sorted subset
/// and `*` returns the full set in order.
#[test]
fn many_entries_span_multiple_batches() {
    let cell = ForkCell::new(ShellState::new());
    let guard = testutil::scratch("glob-many");
    let mut names: Vec<String> = (0..200).map(|i| format!("f{i:03}")).collect();
    for name in ["zzz", "aaa", "keep"] {
        names.push(String::from(name));
    }
    for name in &names {
        std::fs::write(guard.join(name), b"").unwrap();
    }
    names.sort();
    let dir = String::from(guard.to_str().unwrap());
    let expected: Vec<Vec<u8>> = names
        .iter()
        .map(|n| format!("{dir}/{n}").into_bytes())
        .collect();
    assert_eq!(expand_to_bytes(&cell, &format!("{dir}/*")), expected);
    let subset: Vec<Vec<u8>> = (100..200)
        .map(|i| format!("{dir}/f{i:03}").into_bytes())
        .collect();
    assert_eq!(expand_to_bytes(&cell, &format!("{dir}/f1*")), subset);
    // `k*` pins skipping every non-matching entry in the multi-batch set.
    assert_eq!(
        expand_to_bytes(&cell, &format!("{dir}/k*")),
        vec![format!("{dir}/keep").into_bytes()]
    );
}
