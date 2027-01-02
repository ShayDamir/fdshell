#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use alloc::borrow::ToOwned;
use alloc::{collections::VecDeque, format, vec, vec::Vec};

use hashbrown::HashMap;

use sys::ExportedFd;
use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::mask::MaskBit::{Quoted, Unquoted};
use crate::state::{FdVar, ShellState};

use super::Join;
use super::arg::substitute_arg_marked;
use super::fields::word_fields;
use super::mask::Counting;
use super::origin::Origin;
use super::substitute_arg;
use super::substitute_prompt_run;
use super::surface::{EscapeArm, PercentArm, TildeArm};

fn fdvar(fd: sys::LocalFd) -> FdVar {
    FdVar {
        fd,
        trace: sys::Trace::boundary(sys::Origin::Shell),
    }
}

/// Run `f` in a forked child (the shape `wait/tests.rs` uses): the child exits 0
/// on success or a sentinel on a panic — its own harness would otherwise catch
/// the unwind and exit 0, masking the failure — and the parent re-panics on any
/// nonzero status. `sys::exit` (raw `_exit`) so the child skips atexit handlers.
fn in_child(f: impl FnOnce()) {
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok();
            sys::exit(if ok { 0 } else { 100 });
        }
        Some(pidfd) => {
            let status = pidfd.wait_pidfd().unwrap();
            match status {
                sys::siginfo::WaitStatus::Exited(0) => {}
                other => panic!("test child failed: {}", other.exit_code()),
            }
        }
    }
}

fn is_(value: &'static core::ffi::CStr) -> ImportedStr {
    ImportedStr::shell(value.into())
}

fn dummy_cell() -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"hello"), is_(c"world"));
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"empty"), is_(c""));
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"multi_word"), is_(c"two words"));
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"var"), is_(c"value"));
    cell.borrow_mut().unwrap().last_bg_pid = Some(sys::Pid::from_raw(12345));
    cell
}

#[test]
fn dollar_substitutes_matching_var() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"$hello");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"world");
}

#[test]
fn dollar_unknown_var_is_empty() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"$nope");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn nounset_unbound_var_errors() {
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let arg = ShortCStr::from(c"$nope");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { .. }
    ));
}

#[test]
fn nounset_bound_var_is_unaffected() {
    let cell = dummy_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let arg = ShortCStr::from(c"$hello");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"world");
}

#[test]
fn nounset_out_of_range_positional_errors() {
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let arg = ShortCStr::from(c"$1");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var }
            if var.as_bytes().unwrap() == b"1".as_slice()
    ));
}

#[test]
fn nounset_brace_var_errors() {
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let arg = ShortCStr::from(c"${nope}");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"nope"
    ));
}

#[test]
fn nounset_brace_length_errors() {
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let arg = ShortCStr::from(c"${#nope}");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"nope"
    ));
}

#[test]
fn nounset_empty_length_name_is_zero() {
    // `${#}` is the length of the empty name, so there is no parameter to be
    // unbound: bash prints `0` at rc 0 even under `set -u` (brace.rs guards it
    // before the nounset bail).
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let arg = ShortCStr::from(c"${#}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"0");
}

#[test]
fn nounset_indirect_target_unbound_errors() {
    // The message carries the whole `${!q}` body, as bash's `!q: unbound variable`.
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"q"), is_(c"missing"));
    let arg = ShortCStr::from(c"${!q}");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"!q"
    ));
}

#[test]
fn nounset_indirect_empty_target_value_is_a_value() {
    // Task #256, case 1: a target bound to the empty string is a **value**, so
    // `set -u` does not bail and the pattern operator answers the empty result
    // (`resolve/param_value/lookup.rs::indirect_value`, the `Some(val)` arm).
    // bash 5.3.20 measures `[]` at rc 0 for `set -u; x=; v=x; "${!v#q}"`; the
    // task's table claimed rc 1 against a pre-#106 master, and the bail needs
    // an **unbound** target (the row below, and
    // `tests/pattern.rs::empty_indirect_target_value_is_a_value_under_nounset`).
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    bind(&cell, c"v", c"empty");
    let arg = ShortCStr::from(c"${!v#q}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn nounset_indirect_unbound_target_bails_with_a_pattern() {
    // The pattern family consults `set -u`, so an **unbound** indirect target
    // bails through the same shared lookup and the message names the whole body
    // (`!v`), exactly as the plain arm does above (`indirect_value`'s
    // `None if nounset` arm). bash 5.3.20 measures rc 127 in `-c` mode and rc 1
    // in script mode for the unbound-target row.
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    bind(&cell, c"v", c"missing");
    let arg = ShortCStr::from(c"${!v#q}");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"!v"
    ));
}

#[test]
fn indirect_empty_name_errors() {
    // A name bound to the empty string has no target: bash reports
    // `: invalid variable name`, and fdshell now reports the same wording
    // (task #260 — the target is validated on every face).
    let cell = dummy_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"p"), is_(c""));
    let arg = ShortCStr::from(c"${!p}");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::InvalidVariableName { var } if var.is_empty()
    ));
}

#[test]
fn percent_question_substitutes_bound_fd() {
    let cell = dummy_cell();
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .set_fd_var(ShortCStr::from(c"?"), fdvar(rd))
        .unwrap();
    let arg = ShortCStr::from(c"%?");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    // A bound `?` substitutes to its fd number, not the literal `%?` or `?`.
    let bytes = res.as_bytes().unwrap();
    assert!(!bytes.is_empty());
    assert_ne!(bytes, b"?");
    assert_ne!(bytes, b"%?");
}

#[test]
fn percent_question_unbound_is_literal() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"%?");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"%?");
}

#[test]
fn percent_named_fd_unbound_is_literal() {
    // The named form keeps its literal text when the fd is unbound: the fd
    // namespace is a fdshell extension, not a POSIX parameter (README).
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"%nosuchfd");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"%nosuchfd");
}

fn env_cell() -> ForkCell<ShellState> {
    let cell = dummy_cell();
    cell.borrow_mut().unwrap().environ = Vec::new();
    cell
}

/// The arm as the pipeline runs it: the expanded text, its mask, and the
/// splitting signal. The signal is the provenance list of task #222 — the
/// `expanded` bit of task #133 is superseded by it: the helper reports
/// `true` exactly when some byte of the text came from an expansion (the
/// tilde arm deliberately records none).
fn expand_marked(
    cell: &ForkCell<ShellState>,
    word: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
) -> (ShortCStr, Vec<MaskBit>, bool) {
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    expand_marked_cached(cell, &mut cache, word, mask, spans)
}

/// The same helper with a seeded fd-substitution cache (a `%name` pin needs
/// exact fd numbers).
fn expand_marked_cached(
    cell: &ForkCell<ShellState>,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    word: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
) -> (ShortCStr, Vec<MaskBit>, bool) {
    let (text, out_mask, origin) = substitute_arg_marked(
        word,
        mask,
        spans,
        Join::Args,
        PercentArm::Fires,
        TildeArm::Fires,
        EscapeArm::Folds,
        cache,
        cell,
    )
    .unwrap();
    (text, out_mask, !origin.is_empty())
}

#[test]
fn dollar_resolves_inherited_env_var() {
    let cell = env_cell();
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"FOO"), ShortCStr::from(c"bar")));
    let arg = ShortCStr::from(c"$FOO");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"bar");
}

#[test]
fn shell_string_shadows_inherited_env_var() {
    let cell = env_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"FOO"), is_(c"shell"));
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"FOO"), ShortCStr::from(c"bar")));
    let arg = ShortCStr::from(c"$FOO");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"shell");
}

#[test]
fn brace_resolves_inherited_env_var() {
    let cell = env_cell();
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"FOO"), ShortCStr::from(c"bar")));
    let arg = ShortCStr::from(c"${FOO}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"bar");
}

#[test]
fn brace_len_of_inherited_env_var() {
    let cell = env_cell();
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"FOO"), ShortCStr::from(c"bar")));
    let arg = ShortCStr::from(c"${#FOO}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"3");
}

#[test]
fn brace_len_shadows_inherited_env_var() {
    let cell = env_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"FOO"), is_(c"x"));
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"FOO"), ShortCStr::from(c"bar")));
    let arg = ShortCStr::from(c"${#FOO}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"1");
}

#[test]
fn dollar_double_dollar_is_pid() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"$$");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    let pid_str = format!("{}", cell.borrow().unwrap().shell_pid);
    assert_eq!(res.as_bytes().unwrap(), pid_str.as_bytes());
}

#[test]
fn dollar_at_end_is_literal() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"a$");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a$");
}

#[test]
fn dollar_in_middle_of_text() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"prefix.$hello/suffix");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"prefix.world/suffix");
}

#[test]
fn dollar_then_percent_handled_separately() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"$%");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"$%");
}

#[test]
fn dollar_empty_value_produces_nothing() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"x$empty y");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"x y");
}

#[test]
fn dollar_multi_word_value() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"echo $multi_word");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"echo two words");
}

#[test]
fn dollar_followed_by_non_ident_is_literal() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"$.");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"$.");
}

#[test]
fn dollar_dash_expands_active_option_flags() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    // `expand_aliases` is on by default but has no short flag, so `$-` is empty.
    let (res, _) = substitute_arg(&ShortCStr::from(c"x$-y"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"xy");
    cell.borrow_mut().unwrap().options |= crate::options::NOCLOBBER;
    let (res, _) = substitute_arg(&ShortCStr::from(c"$-"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"C");
}

#[test]
fn backslash_dollar_is_literal_unexpanded() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    let (res, _) =
        substitute_arg(&ShortCStr::from(c"a\\$_b"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a$_b");
    let (res, _) =
        substitute_arg(&ShortCStr::from(c"\\$hello"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"$hello");
}

#[test]
fn backslash_backslash_folds_to_single() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    let (res, _) =
        substitute_arg(&ShortCStr::from(c"a\\\\b"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a\\b");
    // `\\` before a live `$var` keeps the variable expanded (bash).
    let (res, _) =
        substitute_arg(&ShortCStr::from(c"\\\\$hello"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"\\world");
}

#[test]
fn backslash_other_char_kept() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    // Quoted (mask all-`true`): POSIX #4.2 keeps the backslash of `\<char>`.
    let quoted = [Quoted; 4];
    let (res, _) =
        substitute_arg(&ShortCStr::from(c"a\\nb"), &quoted, &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a\\nb");
}

#[test]
fn unquoted_escape_pair_drops_the_backslash() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    // POSIX #4.1: the backslash is removed and the escaped byte is protected
    // (mask `true`), so `a\*` is a literal word, not a pattern.
    let (res, mask) =
        substitute_arg(&ShortCStr::from(c"a\\*b"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a*b");
    assert_eq!(mask, vec![Unquoted, Quoted, Unquoted]);
}

#[test]
fn unquoted_escaped_space_is_one_word() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    let (res, mask) =
        substitute_arg(&ShortCStr::from(c"a\\ b"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a b");
    // The escaped space is protected, so IFS splitting never breaks the word.
    assert_eq!(mask, vec![Unquoted, Quoted, Unquoted]);
}

#[test]
fn unquoted_escaped_newline_is_a_line_continuation() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    // Both bytes of `\<newline>` are dropped.
    let (res, mask) =
        substitute_arg(&ShortCStr::from(c"a\\\nb"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"ab");
    assert_eq!(mask, vec![Unquoted, Unquoted]);
}

#[test]
fn trailing_unquoted_backslash_is_kept() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    let (res, mask) =
        substitute_arg(&ShortCStr::from(c"a\\"), &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a\\");
    assert_eq!(mask, vec![Unquoted, Unquoted]);
}

#[test]
fn unquoted_pair_leaves_the_mask_aligned_for_the_next_byte() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    // Word text `a\*bc`: only the trailing `c` was inside double quotes. The
    // unquoted pair must consume exactly two mask bytes, so `c` reads its own
    // bit (the escaped-byte arm's `idx` bump).
    let (res, out_mask) = substitute_arg(
        &ShortCStr::from(c"a\\*bc"),
        &[Unquoted, Unquoted, Unquoted, Unquoted, Quoted],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a*bc");
    assert_eq!(out_mask, vec![Unquoted, Quoted, Unquoted, Quoted]);
}

#[test]
fn line_continuation_leaves_the_mask_aligned_for_the_next_byte() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    // Word text `a\<newline>b`: the `\<newline>` pair drops both bytes, and
    // the `b` that follows was quoted, so its own mask bit must be read.
    let (res, out_mask) = substitute_arg(
        &ShortCStr::from(c"a\\\nb"),
        &[Unquoted, Unquoted, Unquoted, Quoted],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"ab");
    assert_eq!(out_mask, vec![Unquoted, Quoted]);
}

#[test]
fn combined_percent_and_dollar() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"$var and %var");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"value and %var");
}

#[test]
fn dollar_underscore_var() {
    let cell = dummy_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"_my_var"), is_(c"underscore"));
    let arg = ShortCStr::from(c"$_my_var");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"underscore");
}

#[test]
fn brace_substitutes_matching_var() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${hello}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"world");
}

#[test]
fn brace_bang_indirect_expands_target() {
    let cell = dummy_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"p"), is_(c"var"));
    let arg = ShortCStr::from(c"${!p}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"value");
}

#[test]
fn brace_bang_indirect_unset_name_errors() {
    let cell = env_cell();
    let arg = ShortCStr::from(c"${!nope}");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::InvalidIndirect { var } if var.as_bytes().unwrap() == b"nope"
    ));
}

#[test]
fn brace_bang_indirect_unset_target_is_empty() {
    let cell = dummy_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"q"), is_(c"missing"));
    let arg = ShortCStr::from(c"${!q}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn brace_bang_indirect_empty_target_is_empty() {
    let cell = dummy_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"e"), is_(c"empty"));
    let arg = ShortCStr::from(c"${!e}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn brace_bang_empty_name_is_the_last_bg_pid() {
    // `${!}` is bash's last background pid (task #260): the `$!` shape, empty
    // with none, at the same rc 0. The pinned literal retires; `${}` keeps its
    // literal (LESSONS: "A new bail must not steal an accepted literal
    // divergence" — neither rc moves).
    let cell = env_cell();
    cell.borrow_mut().unwrap().last_bg_pid = Some(sys::Pid::from_raw(4242));
    let arg = ShortCStr::from(c"${!}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"4242");
    let cell = env_cell();
    cell.borrow_mut().unwrap().last_bg_pid = None;
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
    // Task #784: under `set -u` the guard routes through `bang_value`, so a
    // job-less `${!}` bails naming `!`, while a pid still answers.
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    cell.borrow_mut().unwrap().last_bg_pid = None;
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"!"
    ));
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    cell.borrow_mut().unwrap().last_bg_pid = Some(sys::Pid::from_raw(4242));
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"4242");
}

#[test]
fn double_bang_indirect_bails_naming_bang() {
    // Task #784: `${!!}` is bash's `bad substitution` (rc 1) on every face,
    // with or without a job — the `indirect_target` guard bails
    // `!: invalid indirect expansion` instead of reading `!` as an unset
    // parameter (the pid digit-run with a job is the same bail).
    let arg = ShortCStr::from(c"${!!}");
    for pid in [None, Some(sys::Pid::from_raw(4242))] {
        let cell = env_cell();
        cell.borrow_mut().unwrap().last_bg_pid = pid;
        let mut cache = HashMap::new();
        let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
        assert!(matches!(
            e.current_context(),
            ResolveError::InvalidIndirect { var } if var.as_bytes().unwrap() == b"!"
        ));
    }
}

#[test]
fn brace_unknown_var_is_empty() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${nope}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn brace_empty_name_is_literal() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"${}");
}

#[test]
fn brace_no_closing_is_literal() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${hello");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"${hello");
}

#[test]
fn brace_hash_no_closing_is_literal() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${#hello");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"${#hello");
}

#[test]
fn param_dash_colon_unset_gives_word() {
    let cell = env_cell();
    let arg = ShortCStr::from(c"${nope:-d}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"d");
}

#[test]
fn param_dash_colon_set_gives_value() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${var:-d}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"value");
}

#[test]
fn param_dash_colon_empty_gives_word() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${empty:-d}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"d");
}

#[test]
fn param_plus_colon_set_gives_word() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${var:+alt}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"alt");
}

#[test]
fn param_plus_colon_unset_gives_empty() {
    let cell = env_cell();
    let arg = ShortCStr::from(c"${nope:+alt}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn param_plus_colon_empty_gives_empty() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${empty:+alt}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn param_assign_colon_sets_and_reuses() {
    let cell = env_cell();
    let arg = ShortCStr::from(c"${Z:=v} [$Z]");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"v [v]");
    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get(&ShortCStr::from(c"Z"))
            .unwrap()
            .value
            .as_bytes()
            .unwrap(),
        b"v"
    );
}

#[test]
fn param_assign_colon_empty_resets_to_word() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${empty:=w}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"w");
    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get(&ShortCStr::from(c"empty"))
            .unwrap()
            .value
            .as_bytes()
            .unwrap(),
        b"w"
    );
}

#[test]
fn param_assign_colon_set_keeps_value() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${var:=other}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"value");
    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get(&ShortCStr::from(c"var"))
            .unwrap()
            .value
            .as_bytes()
            .unwrap(),
        b"value"
    );
}

/// The bytes of a shell string variable: an assertion about where an
/// assignment landed (an empty expansion asserts nothing about the state).
fn var_of(state: &ShellState, name: &'static core::ffi::CStr) -> Vec<u8> {
    state
        .strings
        .get(&ShortCStr::from(name))
        .map(|v| v.value.as_bytes().unwrap().to_vec())
        .unwrap_or_default()
}

#[test]
fn colon_operators_resolve_indirect_names() {
    // `${!ind…}` reads the target `ind` names, the same rule the pattern family
    // uses (task #176): `:-` and `:?` take the target's value, `:+` the word,
    // and `:=` finds the target non-empty so it writes nothing.
    let cell = env_cell();
    bind(&cell, c"ind", c"v");
    bind(&cell, c"v", c"abcabc");
    let m = &[Unquoted; 12];
    assert_eq!(expand(&cell, c"${!ind:-z}", m), b"abcabc");
    assert_eq!(expand(&cell, c"${!ind:+z}", m), b"z");
    assert_eq!(expand(&cell, c"${!ind:?m}", m), b"abcabc");
    assert_eq!(expand(&cell, c"${!ind:=q}", m), b"abcabc");
    assert_eq!(expand(&cell, c"$v", m), b"abcabc");
}

#[test]
fn colon_assign_writes_the_indirect_target() {
    // The write goes to the parameter the reference points at: `x` gets the
    // word, no variable named `!ind` is ever made, and `ind` keeps its own
    // value. `set -u` keeps the assignment at rc 0 (the family's word supplies).
    let cell = env_cell();
    bind(&cell, c"ind", c"x");
    assert_eq!(expand(&cell, c"${!ind:=q}", &[Unquoted; 11]), b"q");
    {
        let state = cell.borrow().unwrap();
        assert_eq!(var_of(&state, c"x"), b"q");
        assert_eq!(var_of(&state, c"ind"), b"x");
        assert!(state.strings.get(&ShortCStr::from(c"!ind")).is_none());
    }
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    bind(&cell, c"ind", c"y");
    assert_eq!(expand(&cell, c"${!ind:=w}", &[Unquoted; 11]), b"w");
    assert_eq!(var_of(&cell.borrow().unwrap(), c"y"), b"w");
}

// The **write** face of the non-name indirect target (task #260, measured bash
// 5.3.20, 2026-12-11). The shared target lookup validates the target on every
// face: a value that is neither a parameter name nor a valid variable name bails
// bash's `{target}: invalid variable name`, so `:=` — and its bare spelling `=`
// the same arm — report it at rc 1 and write nothing, where bash answers
// `a b: invalid variable name` / `a-b: invalid variable name` at rc 1 too.
// (Task #258 pinned the divergence this replaces: the store used to take a
// variable literally named `a b`.)
#[test]
fn colon_assign_writes_a_target_that_is_not_a_name() {
    let cell = env_cell();
    bind(&cell, c"p", c"a b");
    // The lookup itself: a non-name target bails, naming the target.
    {
        let state = cell.borrow().unwrap();
        assert!(matches!(
            state
                .colon_target(&c"!p".into())
                .unwrap_err()
                .current_context(),
            ResolveError::InvalidVariableName { var } if var.as_bytes().unwrap() == b"a b"
        ));
    }
    let m = &[Unquoted; 11];
    for arg in [c"${!p:=q}", c"${!p=q}"] {
        let e =
            substitute_arg(&ShortCStr::from(arg), m, &[], &mut HashMap::new(), &cell).unwrap_err();
        assert!(
            matches!(
                e.current_context(),
                ResolveError::InvalidVariableName { var } if var.as_bytes().unwrap() == b"a b"
            ),
            "{arg:?}"
        );
    }
    // The bail leaves no write behind: neither the bogus key nor `!p` is made,
    // and the reference keeps its own value.
    let state = cell.borrow().unwrap();
    assert!(state.strings.get(&ShortCStr::from(c"a b")).is_none());
    assert!(state.strings.get(&ShortCStr::from(c"!p")).is_none());
    assert_eq!(var_of(&state, c"p"), b"a b");
}

#[test]
fn colon_arms_stay_nounset_exempt_with_indirect_names() {
    // The target is unset: the family's word supplies the value, so `set -u`
    // never bails (`nounset_bails_a_pattern_parameter` is the pattern family).
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    bind(&cell, c"v", c"undef_target");
    let m = &[Unquoted; 12];
    assert_eq!(expand(&cell, c"${!v:-z}", m), b"z");
    assert_eq!(expand(&cell, c"${!v:+z}", m), b"");
    assert_eq!(expand(&cell, c"${!v:=q}", m), b"q");
    assert_eq!(var_of(&cell.borrow().unwrap(), c"undef_target"), b"q");
    // No colon arm reports `UnboundVariable` under `set -u` (bash: every colon
    // operator carries its own word); `:?` keeps its own bail.
    for arg in [
        c"${undef:-z}",
        c"${undef:+z}",
        c"${undef:=q}",
        c"${undef:?m}",
    ] {
        if let Err(e) = substitute_arg(&ShortCStr::from(arg), m, &[], &mut HashMap::new(), &cell) {
            assert!(
                !matches!(e.current_context(), ResolveError::UnboundVariable { .. }),
                "{arg:?}"
            );
        }
    }
}

#[test]
fn colon_arms_bail_on_an_unresolvable_indirect_reference() {
    // A name that is unbound names no target (`InvalidIndirect`, bash's
    // `nope: invalid indirect expansion`), and a name bound to the empty string
    // names one that is not a name either (`InvalidVariableName`, bash's
    // `: invalid variable name`, task #260): the word rescues neither, so every
    // colon arm takes the same bail as the pattern family.
    let cell = env_cell();
    let m = &[Unquoted; 12];
    let cases: [(&'static core::ffi::CStr, &[u8], bool); 8] = [
        (c"${!nope:-z}", b"nope", false),
        (c"${!nope:+z}", b"nope", false),
        (c"${!nope:?m}", b"nope", false),
        (c"${!nope:=q}", b"nope", false),
        (c"${!empty:-z}", b"", true),
        (c"${!empty:+z}", b"", true),
        (c"${!empty:?m}", b"", true),
        (c"${!empty:=q}", b"", true),
    ];
    for (arg, want, invalid_name) in cases {
        let e =
            substitute_arg(&ShortCStr::from(arg), m, &[], &mut HashMap::new(), &cell).unwrap_err();
        let ok = if invalid_name {
            matches!(
                e.current_context(),
                ResolveError::InvalidVariableName { var } if var.as_bytes().unwrap() == want
            )
        } else {
            matches!(
                e.current_context(),
                ResolveError::InvalidIndirect { var } if var.as_bytes().unwrap() == want
            )
        };
        assert!(ok, "{arg:?}");
    }
    // The two `:=` bails left no write behind.
    assert!(
        cell.borrow()
            .unwrap()
            .strings
            .get(&ShortCStr::from(c"nope"))
            .is_none()
    );
    assert!(
        cell.borrow()
            .unwrap()
            .strings
            .get(&ShortCStr::from(c"empty"))
            .is_some_and(|v| v.value.is_empty())
    );
    // The write-target lookup itself: a plain name writes itself, `!name`
    // writes the target its value names, the degenerate `!` writes the body it
    // was scanned as, and an unresolvable reference bails with no write.
    bind(&cell, c"ind", c"var");
    let state = cell.borrow().unwrap();
    let targets: [(&'static core::ffi::CStr, &[u8]); 3] =
        [(c"var", b"var"), (c"!ind", b"var"), (c"!", b"!")];
    for (name, want) in targets {
        assert_eq!(
            state
                .colon_target(&name.into())
                .unwrap()
                .as_bytes()
                .unwrap(),
            want,
            "{name:?}"
        );
    }
    assert!(matches!(
        state
            .colon_target(&c"!nope".into())
            .unwrap_err()
            .current_context(),
        ResolveError::InvalidIndirect { .. }
    ));
    // The empty target of a **named** reference bails the new variant.
    assert!(matches!(
        state
            .colon_target(&c"!empty".into())
            .unwrap_err()
            .current_context(),
        ResolveError::InvalidVariableName { .. }
    ));
}

#[test]
fn degenerate_name_is_the_parameter_itself() {
    // The scan name is exactly `!` (task #742): it is the parameter `$!`.
    // With a job the colon family answers the pid through `:-` and its word
    // through `:+` (the value is set and non-empty), nounset-exempt; the
    // assign arms take the value and write nothing. Without a job `!` is
    // unset — `:-` takes the word, `:+` prints nothing — and both assign
    // spellings bail `CannotAssign`, bash's rc-1 form (the `${!}` guard and
    // the `?` form are integration pins).
    let cell = env_cell();
    let m = &[Unquoted; 8];
    assert_eq!(expand(&cell, c"${!:-z}", m), b"12345");
    assert_eq!(expand(&cell, c"${!:+z}", m), b"z");
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert_eq!(expand(&cell, c"${!:-z}", m), b"12345");
    assert_eq!(expand(&cell, c"${!:+z}", m), b"z");
    assert_eq!(expand(&cell, c"${!=z}", m), b"12345");
    assert_eq!(expand(&cell, c"${!:=z}", m), b"12345");
    let cell = dummy_cell();
    cell.borrow_mut().unwrap().last_bg_pid = None;
    assert_eq!(expand(&cell, c"${!:-z}", m), b"z");
    assert_eq!(expand(&cell, c"${!:+z}", m), b"");
    for arg in [c"${!=z}", c"${!:=z}"] {
        let e =
            substitute_arg(&ShortCStr::from(arg), m, &[], &mut HashMap::new(), &cell).unwrap_err();
        assert!(
            matches!(e.current_context(), ResolveError::CannotAssign { .. }),
            "{arg:?} must bail the parameter form"
        );
    }
}

#[test]
fn param_question_colon_set_gives_value() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${var:?err}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"value");
}

#[test]
fn param_question_colon_unset_errors_with_word() {
    let cell = env_cell();
    let arg = ShortCStr::from(c"${nope:?boom}");
    let mut cache = HashMap::new();
    let err = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        err.current_context(),
        crate::error::resolve::ResolveError::ParamNullOrNotSet { word, .. }
            if word.eq_bytes(b"boom")
    ));
}

#[test]
fn param_question_colon_empty_errors() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${empty:?boom}");
    let mut cache = HashMap::new();
    let err = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        err.current_context(),
        crate::error::resolve::ResolveError::ParamNullOrNotSet { word, .. }
            if word.eq_bytes(b"boom")
    ));
}

#[test]
fn param_question_colon_unset_uses_default_message() {
    let cell = env_cell();
    let arg = ShortCStr::from(c"${nope:?}");
    let mut cache = HashMap::new();
    let err = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        err.current_context(),
        crate::error::resolve::ResolveError::ParamNullOrNotSet { word, .. }
            if word.eq_bytes(b"parameter null or not set")
    ));
}

/// The bare `?` arm's default message is its own: a null value is **set** for the
/// bare spelling, so this arm can only report a name that is not set — bash's
/// `u: parameter not set`, where the colon arm above says `null or not set`.
#[test]
fn param_question_bare_unset_uses_default_message() {
    let cell = env_cell();
    let arg = ShortCStr::from(c"${nope?}");
    let mut cache = HashMap::new();
    let err = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        err.current_context(),
        crate::error::resolve::ResolveError::ParamNullOrNotSet { word, .. }
            if word.eq_bytes(b"parameter not set")
    ));
    // A null value is not unset for this arm, so the same row with `empty` set
    // (to nothing) prints the value and reports nothing.
    let cell = dummy_cell();
    assert_eq!(expand(&cell, c"${empty?m}", &[]), b"");
    // With a word, the bare arm reports the word — bash's `u: m`, the same report
    // the colon arm's `param_question_colon_unset_errors_with_word` pins.
    let cell = env_cell();
    let mut cache = HashMap::new();
    let err =
        substitute_arg(&ShortCStr::from(c"${nope?m}"), &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        err.current_context(),
        crate::error::resolve::ResolveError::ParamNullOrNotSet { word, .. }
            if word.eq_bytes(b"m")
    ));
}

/// One arm, two spellings: the arms are written once and the spelling answers the
/// single bit `op.rs` keeps — whether a null value counts as unset. `var` is set
/// non-empty, `empty` is set to nothing, `nope` is unset. Every row is bash 5.3.9's
/// answer (`bash -c`, one process per row so no `=` write leaks between rows), and
/// fdshell agrees on all of them.
#[test]
fn the_word_carrying_arms_answer_both_spellings() {
    // The four arms × both spellings × the three name states, bail rows aside.
    for (arg, want) in [
        (c"${var:-alt}", b"value".as_slice()),
        (c"${var:+alt}", b"alt".as_slice()),
        (c"${var:=alt}", b"value".as_slice()),
        (c"${var:?alt}", b"value".as_slice()),
        (c"${var-alt}", b"value".as_slice()),
        (c"${var+alt}", b"alt".as_slice()),
        (c"${var=alt}", b"value".as_slice()),
        (c"${var?alt}", b"value".as_slice()),
        (c"${empty:-alt}", b"alt".as_slice()),
        (c"${empty:+alt}", b"".as_slice()),
        (c"${empty:=alt}", b"alt".as_slice()),
        (c"${empty-alt}", b"".as_slice()),
        (c"${empty+alt}", b"alt".as_slice()),
        (c"${empty=alt}", b"".as_slice()),
        (c"${empty?alt}", b"".as_slice()),
        (c"${nope:-alt}", b"alt".as_slice()),
        (c"${nope:+alt}", b"".as_slice()),
        (c"${nope:=alt}", b"alt".as_slice()),
        (c"${nope-alt}", b"alt".as_slice()),
        (c"${nope+alt}", b"".as_slice()),
        (c"${nope=alt}", b"alt".as_slice()),
    ] {
        let cell = env_cell();
        assert_eq!(expand(&cell, arg, &[]), want, "{arg:?}");
    }
}

#[test]
fn param_operator_on_environ_var_counts_set() {
    let cell = env_cell();
    cell.borrow_mut().unwrap().environ =
        vec![(ShortCStr::from(c"ENVV"), ShortCStr::from(c"envval"))];
    let arg = ShortCStr::from(c"${ENVV:-d}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"envval");
}

#[test]
fn a_lone_colon_in_the_scan_body_is_the_substring_marker() {
    // Task #175: the `:` is the marker, `x:-w` the body — both operands are
    // unset names, arithmetic answers 0 (bash's model), and offset 0 with
    // length 0 is the empty slice. bash 5.3.20 answers the same, empty at rc 0.
    let cell = env_cell(); // seeds `var` -> `value`
    let arg = ShortCStr::from(c"${var:x:-w}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn pattern_word_expansion_unit_rows() {
    // Task #174 at unit level (the integration pair is
    // `tests/pattern.rs::the_matcher_sees_the_output_mask`): the matcher reads
    // the pipeline's **output** mask. An unquoted `$p` expands and the result's
    // `*` stays a metacharacter; a quoted `"$p"` never expands (the byte-level
    // quote rule), so that pattern is the literal reference text.
    let word = ShortCStr::from(c"${hello#$p}");
    let cell = dummy_cell(); // the seeded state answers `p` with `w*`
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"p"), ShortCStr::from(c"w*")));
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&word, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"orld");
    let mask = [
        Unquoted, Unquoted, Unquoted, Unquoted, Unquoted, Unquoted, Unquoted, Unquoted, Quoted,
        Quoted, Unquoted,
    ];
    let (res, _) = substitute_arg(&word, &mask, &[8], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"world"); // the literal pattern matches nothing
}

#[test]
fn brace_inside_text() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"a${hello}b");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"aworldb");
}

#[test]
fn tilde_expands_to_home() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"~");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    let home = std::env::var("HOME").unwrap();
    assert_eq!(res.as_bytes().unwrap(), home.as_bytes());
}

#[test]
fn tilde_slash_expands() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"~/foo");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    let home = std::env::var("HOME").unwrap();
    assert_eq!(res.as_bytes().unwrap(), format!("{}/foo", home).as_bytes());
}

#[test]
fn tilde_user_remains_literal() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"~nobody/bar");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"~nobody/bar");
}

#[test]
fn tilde_mid_word_untouched() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"a~");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a~");
}

// Tilde expansion must keep the quote mask aligned: the expansion inherits
// the tilde's bit, and later original bytes keep their own bits even though
// the expansion consumed input from the shared peekable. The tilde's own bit
// is `false`, because a leading `~` whose prefix is quoted never reaches the
// arm at all (the two tests below). The shape is constrained by task #281:
// a **quoted `/` in the prefix** makes the word a literal-tilde row, so an
// alignment test must quote a byte *after* the slash (`~/"a"`, not `~"/a"`),
// or it silently tests the gate instead of the alignment.
#[test]
fn tilde_expansion_keeps_mask_alignment() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"~/a");
    let mut cache = HashMap::new();
    let (res, mask_out) =
        substitute_arg(&arg, &[Unquoted, Unquoted, Quoted], &[], &mut cache, &cell).unwrap();
    let home = std::env::var("HOME").unwrap();
    assert_eq!(res.as_bytes().unwrap(), format!("{}/a", home).as_bytes());
    // The expanded HOME bytes are unquoted; the trailing `/a` keeps the
    // word's own bits.
    assert!(
        mask_out
            .iter()
            .take(home.len())
            .copied()
            .all(|b| !b.quoted())
    );
    assert!(
        !mask_out
            .get(home.len())
            .copied()
            .is_some_and(MaskBit::quoted),
        "the `/` follows the expansion unquoted, so it keeps a `false` bit"
    );
    assert!(
        mask_out
            .get(home.len() + 1)
            .copied()
            .is_some_and(MaskBit::quoted),
        "the byte after it must keep its own (quoted) bit"
    );
}

// A quoted `~` is a literal byte: POSIX removes the quotes after tilde
// expansion, and bash keeps `printf "[%s]" "~"` → `[~]` and
// `printf "[%s]" "~/x"` → `[~/x]`. The mask's first bit is the part of the
// gate #269 added, so the arm must not run at all — the word records no
// splittable byte. Task #281 widens the gate to the whole tilde-prefix.
#[test]
fn tilde_quoted_first_bit_is_literal() {
    let cell = dummy_cell();
    let (res, mask, expanded) = expand_marked(&cell, &ShortCStr::from(c"~"), &[Quoted], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"~");
    assert_eq!(mask, vec![Quoted]);
    assert!(!expanded, "a quoted `~` runs no expansion arm");
    let (res, mask, expanded) = expand_marked(
        &cell,
        &ShortCStr::from(c"~/x"),
        &[Quoted, Quoted, Quoted],
        &[],
    );
    assert_eq!(res.as_bytes().unwrap(), b"~/x");
    assert_eq!(mask, vec![Quoted, Quoted, Quoted]);
    assert!(!expanded);
}

// The gate is **not** bit 0 alone (task #281, POSIX #2.6.1): a tilde expands
// only when no quoted character appears in the **tilde-prefix** — the word's
// bytes from `~` through the first `/` inclusive. Measured in bash 5.3.9 with
// `HOME=/h/o/m/e`, rc 0 in both shells on every row:
//
// ```text
// printf "[%s]" ~"/*"      → [~/*]        printf "[%s]" ~"/*"/sub → [~/*/sub]
// printf "[%s]" ~"/x"      → [~/x]        printf "[%s]" ~'/'x     → [~/x]
// printf "[%s]" ~"a"b      → [~ab]        printf "[%s]" ~a"b"     → [~ab]
// printf "[%s]" ~a/"x"     → [~a/x]       printf "[%s]" ~"root"/* → [~root/*]
// ```
//
// With no `/` the whole word is the prefix (`~"a"b`, `~a"b"`), and the
// terminating `/`'s own bit counts (`~"/*"`, `~"/x"`, `~'/'x`). `~\/x` →
// `~/x` and `~\*` → `~*` agree with bash **by construction**: the arm only
// fires when the byte after `~` is `/` or the end of the word, so a `\<char>`
// there is already unexpandable — POSIX counts `\X` as a quoted character and
// fdshell agrees on every observable row, so `prefix_quoted` deliberately has
// no backslash branch (unobservable without a `~user` lookup).
//
// Every expectation is literal, so these rows need no `HOME`; the `~` must
// keep its own unquoted bit through the copy loop, and a suppressed prefix
// records no splittable byte.
#[test]
fn quoted_tilde_prefix_stays_literal() {
    let cell = dummy_cell();
    for (word, mask, spans) in [
        // `~"/*"`: the only quoted byte is the terminating `/`.
        (c"~/*", &[Unquoted, Quoted, Quoted][..], &[][..]),
        // `~"/x"`, and the single-quote spelling `~'/'x`.
        (c"~/x", &[Unquoted, Quoted, Unquoted][..], &[]),
        // `~"/*"/sub`: the quote ends before the rest of the word.
        (c"~/*/sub", &[Unquoted, Quoted, Quoted, Unquoted][..], &[]),
        // `~"a"b`: no `/` ⇒ the whole word is the prefix.
        (c"~ab", &[Unquoted, Quoted, Unquoted][..], &[]),
        // `~a"b"`: same, quoted after the unquoted user-name bytes.
        (c"~ab", &[Unquoted, Unquoted, Quoted][..], &[]),
        // `~root/*` from `~"root"/*`: quoted name, unquoted slash.
        (
            c"~root/*",
            &[Unquoted, Quoted, Quoted, Quoted, Quoted, Unquoted, Unquoted][..],
            &[],
        ),
        // Agreement row, documented: the prefix is unquoted so the arm fires
        // and `a` is not `/`, so the tilde stays literal on its own rule.
        (c"~a/x", &[Unquoted, Unquoted, Unquoted, Quoted][..], &[]),
        // Task #321: the quote pairs below contribute **no bytes**, so no mask
        // bit says they were quoted — only `spans` records them (the word text
        // and an all-unquoted mask are what the tokenizer yields).
        // `~""`, `~''` ⇒ text `~`, pair at index 1.
        (c"~", &[Unquoted][..], &[1]),
        // `~""/x`, `~''/x` ⇒ text `~/x`, pair at index 1.
        (c"~/x", &[Unquoted, Unquoted, Unquoted][..], &[1]),
        // `~""''/x`: two adjacent pairs, both at index 1.
        (c"~/x", &[Unquoted, Unquoted, Unquoted][..], &[1, 1]),
        // `""~/x`: the pair sits at index 0, *before* the `~`; bash keeps the
        // word literal, so the span scan is inclusive of index 0.
        (c"~/x", &[Unquoted, Unquoted, Unquoted][..], &[0]),
        // `~""x` ⇒ text `~x`, pair at index 1: bash prints `[~x]`.
        (c"~x", &[Unquoted, Unquoted][..], &[1]),
        // `~""x/y` ⇒ text `~x/y`, pair at index 1: bash prints `[~x/y]`.
        (c"~x/y", &[Unquoted, Unquoted, Unquoted][..], &[1]),
    ] {
        let arg = ShortCStr::from(word);
        let (res, mask_out, expanded) = expand_marked(&cell, &arg, mask, spans);
        let text = res.as_bytes().unwrap();
        let want: Vec<MaskBit> = (0..text.len())
            .map(|i| mask.get(i).copied().unwrap_or(MaskBit::Unquoted))
            .collect();
        assert_eq!(
            text,
            word.to_bytes(),
            "{word:?} + spans {spans:?}: a quoted tilde-prefix is never expanded"
        );
        assert_eq!(mask_out, want, "{word:?}: every byte keeps its own bit");
        assert!(!expanded, "{word:?}: a quoted prefix runs no expansion arm");
    }
}

// The zero-byte span is a prefix byte only up to the prefix's end (the first
// `/`, inclusive): measured in bash 5.3.9 with `HOME=/h/o/m/e`, rc 0 in both
// shells, `printf "[%s]" ~/""` prints `[<HOME>/]` and `~/x""` prints
// `[<HOME>/x]`, while `~""` and `~""/x` stay literal. Task #321.
#[test]
fn zero_byte_quote_span_after_the_prefix_still_expands() {
    let cell = dummy_cell();
    let home = std::env::var("HOME").unwrap();
    for (word, spans, rest) in [
        // `~/""`: the pair is at index 2, the prefix ends at the `/` (index 1).
        (c"~/", &[2][..], "/"),
        // `~/x""`: the pair is at index 3, after the prefix.
        (c"~/x", &[3][..], "/x"),
    ] {
        let arg = ShortCStr::from(word);
        let mask = vec![Unquoted; word.to_bytes().len()];
        let (res, _mask_out, expanded) = expand_marked(&cell, &arg, &mask, spans);
        let want = format!("{home}{rest}");
        assert_eq!(
            res.as_bytes().unwrap(),
            want.as_bytes(),
            "{word:?} + spans {spans:?}: bash prints [{want}]"
        );
        // The tilde arm deliberately records no origin bytes (its output is
        // never an IFS split point, task #222), so `expanded` stays false.
        assert!(
            !expanded,
            "{word:?}: a tilde expansion records no splittable byte"
        );
    }
}

// The prefix ends at the first `/` **inclusive**, so a quoted byte *after* the
// slash leaves the tilde expandable: bash's `printf "[%s]" ~/"x"` prints
// `[<HOME>/x]` (measured with `HOME=/h/o/m/e`). Task #269 pinned this shape as
// `~/x` with the mask `[Unquoted, Quoted, Quoted]`, i.e. the word `~"/x"`, and task
// #281 measured that row in bash as `[~/x]`: a quoted `/` *is* a quoted
// character in the tilde-prefix. See `quoted_tilde_prefix_stays_literal`.
#[test]
fn tilde_quoted_after_slash_still_expands() {
    let cell = dummy_cell();
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(
        &ShortCStr::from(c"~/x"),
        &[Unquoted, Unquoted, Quoted],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    let home = std::env::var("HOME").unwrap();
    assert_eq!(res.as_bytes().unwrap(), format!("{}/x", home).as_bytes());
}

// Task #282: `~` reads the `HOME` **shell variable** — `ShellState::var_value`,
// the shell's own `strings` first and the inherited `environ` as the fallback —
// exactly the lookup `$HOME` uses (POSIX #2.6.1). Measured in bash 5.3.9:
//
// ```text
// HOME=/tmp/H; printf "[%s] %s" ~ "$HOME"  → [/tmp/H] /tmp/H
// HOME=/tmp/H; printf "[%s]" ~/x           → [/tmp/H/x]
// HOME=;       printf "[%s]" ~/x           → [/x]
// env -u HOME; printf "[%s]" ~             → [/home/damir]   (login directory)
// ```
//
// `State`/`Env` below name the two tables; the rows whose two tables disagree
// are what a `getenv`-based lookup cannot pass.
fn set_state_home(cell: &ForkCell<ShellState>, value: &'static core::ffi::CStr) {
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"HOME"), is_(value));
}

fn set_env_home(cell: &ForkCell<ShellState>, value: &'static core::ffi::CStr) {
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"HOME"), ShortCStr::from(value)));
}

#[test]
fn tilde_follows_the_shell_variable_home() {
    let cell = dummy_cell();
    set_state_home(&cell, c"/h/o/m/e");
    let mut cache = HashMap::new();
    for (word, want) in [(c"~", c"/h/o/m/e"), (c"~/x", c"/h/o/m/e/x")] {
        let (res, _) = substitute_arg(&ShortCStr::from(word), &[], &[], &mut cache, &cell).unwrap();
        assert_eq!(res.as_bytes().unwrap(), want.to_bytes(), "{word:?}");
    }
    // The row is only meaningful while the shell variable and the process
    // environment of this test process disagree.
    assert_ne!(
        ShortCStr::from(c"/h/o/m/e").as_bytes().unwrap(),
        std::env::var("HOME").unwrap().as_bytes()
    );
}

#[test]
fn tilde_state_home_beats_the_inherited_home() {
    let cell = env_cell();
    set_env_home(&cell, c"env/home");
    set_state_home(&cell, c"/h/o/m/e");
    let mut cache = HashMap::new();
    for (word, want) in [(c"~", c"/h/o/m/e"), (c"~/x", c"/h/o/m/e/x")] {
        let (res, _) = substitute_arg(&ShortCStr::from(word), &[], &[], &mut cache, &cell).unwrap();
        assert_eq!(res.as_bytes().unwrap(), want.to_bytes(), "{word:?}");
    }
}

#[test]
fn tilde_falls_back_to_the_inherited_home() {
    // `HOME` set only in the inherited environment: the documented fallback
    // (`$HOME` resolves the same way — `dollar_resolves_inherited_env_var`).
    let cell = env_cell();
    set_env_home(&cell, c"a,b");
    let mut cache = HashMap::new();
    for (word, want) in [(c"~", c"a,b"), (c"~/x", c"a,b/x")] {
        let (res, _) = substitute_arg(&ShortCStr::from(word), &[], &[], &mut cache, &cell).unwrap();
        assert_eq!(res.as_bytes().unwrap(), want.to_bytes(), "{word:?}");
    }
}

#[test]
fn tilde_unset_home_pushes_nothing() {
    // `HOME` in neither table: fdshell pushes nothing. bash reads a login
    // directory from the password database (`env -u HOME; printf %s ~` →
    // `/home/damir`) — an accepted divergence (README), pinned here as-is.
    let cell = env_cell();
    let mut cache = HashMap::new();
    for (word, want) in [(c"~", c""), (c"~/x", c"/x")] {
        let (res, _) = substitute_arg(&ShortCStr::from(word), &[], &[], &mut cache, &cell).unwrap();
        assert_eq!(res.as_bytes().unwrap(), want.to_bytes(), "{word:?}");
    }
}

#[test]
fn tilde_empty_home_expands_to_empty() {
    // `HOME=""` is set-but-empty, so bash expands it to the empty string:
    // `HOME=; printf "[%s]" ~/x` → `[/x]`, `… ~` → `[]`. POSIX #2.6.1 would
    // want a login directory for an empty `HOME` too; bash does not, and this
    // row is agreement — do not "align" it with POSIX.
    let cell = env_cell();
    set_state_home(&cell, c"");
    set_env_home(&cell, c"a,b");
    let mut cache = HashMap::new();
    for (word, want) in [(c"~", c""), (c"~/x", c"/x")] {
        let (res, _) = substitute_arg(&ShortCStr::from(word), &[], &[], &mut cache, &cell).unwrap();
        assert_eq!(res.as_bytes().unwrap(), want.to_bytes(), "{word:?}");
    }
}

#[test]
fn nounset_unset_home_tilde_is_not_an_error() {
    // The tilde arm goes through `var_value`, not the nounset-checked
    // `param_value` path: `set -u; printf "[%s]" ~` is `[]` with rc 0 in bash.
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let (res, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"~"), &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"");
    assert!(!expanded);
    let (res, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"~/x"), &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"/x");
    assert!(!expanded);
}

// Gate + state lookup in one word: the prefix stays unquoted, so the arm
// fires on the **state** `HOME` and only the byte after the `/` is quoted —
// bash's `HOME=/h/o/m/e; printf "[%s]" ~/"x"` prints `[/h/o/m/e/x]`.
#[test]
fn tilde_state_home_with_quoted_tail_expands() {
    let cell = env_cell();
    set_state_home(&cell, c"/h/o/m/e");
    set_env_home(&cell, c"a,b");
    let (res, mask, expanded) = expand_marked(
        &cell,
        &ShortCStr::from(c"~/x"),
        &[Unquoted, Unquoted, Quoted],
        &[],
    );
    let home = c"/h/o/m/e".to_bytes();
    assert_eq!(res.as_bytes().unwrap(), [home, b"/x"].concat().as_slice());
    let mut want = vec![Unquoted; home.len() + 1];
    want.push(MaskBit::Quoted);
    assert_eq!(mask, want, "the expanded bytes inherit the `~`'s bit");
    assert!(!expanded, "the tilde records no splittable bytes");
}

// Field splitting applies to the bytes an expansion produced (POSIX 2.6.5),
// so `substitute_args` feeds the provenance list to the splitter (task #222,
// superseding the `expanded` bit of task #133). A word whose arms produced
// no bytes has no splittable byte: `IFS=,; a=,; set -- $a` is one word whose
// expansion has exactly the raw word's length. The pins below fail if any
// arm (or the literal path) records the wrong span.
#[test]
fn literal_word_marks_no_expansion() {
    let cell = dummy_cell();
    let (res, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"a,b"), &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a,b");
    assert!(!expanded, "a literal word performed no expansion");
}

#[test]
fn backslash_protected_delimiter_marks_no_expansion() {
    // `a\,b`: `\X` removes the backslash and protects the byte through the
    // mask (POSIX #4.1) — no expansion ran, and the protected delimiter never
    // delimits, so the splitter keeps the word whole on its own.
    let cell = dummy_cell();
    let (res, mask, expanded) = expand_marked(&cell, &ShortCStr::from(c"a\\,b"), &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a,b");
    assert_eq!(mask, vec![Unquoted, Quoted, Unquoted]);
    assert!(!expanded);
}

#[test]
fn dollar_var_marks_expansion() {
    let cell = dummy_cell();
    let (_, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"$hello"), &[], &[]);
    assert!(expanded);
}

#[test]
fn bare_dollar_marks_expansion() {
    // The literal `$` the fallback arm pushes is arm output: the span covers
    // it, so the word reaches the splitter exactly as before task #133.
    let cell = dummy_cell();
    let (_, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"$"), &[], &[]);
    assert!(expanded);
}

#[test]
fn dollar_at_without_positionals_records_no_splittable_bytes() {
    // `$@` with an empty deque produces no bytes, so nothing may split; the
    // word-level rule (the empty word yields no word) is pinned by the
    // task #219 integration pins in `tests/wordsplit.rs`.
    let cell = dummy_cell();
    let (res, mask, expanded) = expand_marked(&cell, &ShortCStr::from(c"$@"), &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"");
    assert!(mask.is_empty());
    assert!(!expanded);
}

#[test]
fn empty_command_subst_records_no_splittable_bytes() {
    // `$(true)` expands to nothing: no expansion byte exists to delimit.
    // The word-level rule — the empty unquoted word is no word, bash splits
    // its empty result — is pinned by `unquoted_empty_cmd_subst_is_no_words`
    // in `tests/cmd_subst.rs`.
    let cell = dummy_cell();
    let (res, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"$(true)"), &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"");
    assert!(!expanded);
}

#[test]
fn bound_percent_fd_marks_expansion() {
    let cell = dummy_cell();
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .set_fd_var(ShortCStr::from(c"?"), fdvar(rd))
        .unwrap();
    let (_, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"%?"), &[], &[]);
    assert!(expanded);
}

#[test]
fn unbound_percent_fd_marks_no_expansion() {
    // Task #252: the literal fallback records nothing — a plain `%` and an
    // unbound `%name` copy literal input bytes, and literal text never
    // delimits (LESSONS: "Field splitting is an expansion-only rule"). Bash,
    // which has no `%` namespace, keeps `a%nosuchfd`/`a%%b` whole under any
    // IFS; the measured rows are pinned in `tests/wordsplit.rs`.
    let cell = dummy_cell();
    let (_, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"%nosuchfd"), &[], &[]);
    assert!(!expanded, "an unbound `%name` records no expansion bytes");
    let (_, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"%"), &[], &[]);
    assert!(!expanded, "a plain `%` records no expansion bytes");
}

#[test]
fn leading_tilde_output_is_never_splittable() {
    // `~` pushed $HOME, and the home bytes are **literal** in the provenance
    // (task #222): bash never splits tilde output, so a literal `IFS` byte in
    // `$HOME` stays content — pinned end to end by
    // `tests/wordsplit.rs::tilde_output_is_never_split_by_ifs` (`~` →
    // `[a,b]`, `~/x` → `[a,b/x]`, and the quoted-tilde contrast `"~"$HOME` →
    // `[~a][b]`, where the `$HOME` bytes *are* splittable).
    let cell = dummy_cell();
    let (res, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"~"), &[], &[]);
    let home = std::env::var("HOME").unwrap();
    assert_eq!(res.as_bytes().unwrap(), home.as_bytes());
    assert!(!expanded, "the tilde records no splittable bytes");
    // Task #282: the same rule for a `HOME` that comes from the shell's own
    // table, not the inherited environment (bash: `IFS=,; HOME=a,b; printf
    // %s ~` is the single field `[a,b]`).
    let cell = env_cell();
    set_state_home(&cell, c"a,b");
    let (res, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"~"), &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a,b");
    assert!(
        !expanded,
        "state `HOME` bytes are as un-splittable as any other"
    );
}

#[test]
fn tilde_user_marks_no_expansion() {
    // `~user` is literal here (README), so the word performed no expansion
    // and a literal `IFS` byte inside it must not split it. An unset `HOME`
    // records nothing either: the tilde arm never produces a span (§ above).
    let cell = dummy_cell();
    let (res, _, expanded) = expand_marked(&cell, &ShortCStr::from(c"~nobody:x"), &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"~nobody:x");
    assert!(!expanded);
}

#[test]
fn dollar_bang_returns_last_bg_pid() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"$!");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"12345");
}

#[test]
fn dollar_bang_no_bg_returns_empty() {
    let s_cell = ForkCell::new(ShellState::new());
    s_cell
        .borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"hello"), is_(c"world"));
    s_cell.borrow_mut().unwrap().last_bg_pid = None;
    let arg = ShortCStr::from(c"$!");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &s_cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
    // Task #784: under `set -u` the `$!` arm routes through `bang_value`, so
    // a job-less `$!` bails naming `!` (bash reports `$!:`; the `$`-prefix
    // difference is the accepted `$10` report divergence, not a new variant).
    s_cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &s_cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"!"
    ));
}

#[test]
fn dollar_bang_in_text() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"job=$! done");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"job=12345 done");
}

#[test]
fn brace_hash_known_var_returns_length() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${#hello}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"5");
}

#[test]
fn brace_hash_empty_var_returns_zero() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${#empty}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"0");
}

#[test]
fn brace_hash_unknown_var_is_zero() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"${#nope}");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"0");
}

#[test]
fn brace_hash_in_text() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"len=${#hello} end");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"len=5 end");
}

// --- the `${#…}` arm's names: the guard and the parameter layer (#706) ---

#[test]
fn the_length_arm_rejects_a_name_that_is_not_an_identifier() {
    // The arm reads the body up to `}` as one plain name and never consults the
    // identifier predicate for the store row: task #706 makes a name that is
    // neither a parameter name nor an identifier bail the family's
    // `{name}: invalid variable name` (bash's rc 1, its own `bad substitution`
    // wording — README's divergence bullet). Task #173 froze these rows as `0`.
    let cell = env_cell();
    let rows: [(&'static core::ffi::CStr, &[u8]); 3] = [
        (c"${# }", b" "),
        (c"${#x:-y}", b"x:-y"),
        (c"${#a b}", b"a b"),
    ];
    for (arg, want) in rows {
        let e = substitute_arg(&ShortCStr::from(arg), &[], &[], &mut HashMap::new(), &cell)
            .unwrap_err();
        assert!(
            matches!(
                e.current_context(),
                ResolveError::InvalidVariableName { var } if var.as_bytes().unwrap() == want
            ),
            "{arg:?}"
        );
    }
    // CATCHING_MUTANTS rule 19: a helper-level call may feed the arm a name the
    // program cannot produce, so the store's own reach must be pinned by bytes —
    // an identifier the arm accepts is measured through the store.
    bind(&cell, c"zz", c"abcd");
    assert_eq!(expand(&cell, c"${#zz}", &[]), b"4");
}

#[test]
fn the_length_arm_answers_the_parameter_layer_for_special_names() {
    // Task #259: the arm resolves a positional and the special parameters
    // through the shared index map, so `${#1}` is the length of the positional's
    // **value** and `${#*}`/`${#@}` are the positional **count** — bash measures
    // them as `$#`, never the join length (measured `[1] [1] [2] [2] [1] [3] [4]`
    // for `1 2 * @ ? - 0` with `set -- a b`, bash 5.3.20 on this host; the `-`
    // and `0` numbers are bash's own flag string and `$0`, so they stay
    // comments). This cell binds `$0`=`arg0`, `$1`=`arg1`, `$2`=`arg2`, so the
    // value lengths are `4`, the count is `2`, and `${#?}` is the length of the
    // rendered status. The value arm's answers on the same names are the
    // contrast rows below — the length/value pairing is the pin's teeth.
    let cell = positional_cell();
    for (arg, want) in [
        (c"${#1}", b"4"),
        (c"${#2}", b"4"),
        (c"${#0}", b"4"),
        (c"${#*}", b"2"),
        (c"${#@}", b"2"),
        (c"${#?}", b"1"),
        (c"${#-}", b"0"),
    ] {
        assert_eq!(expand(&cell, arg, &[]), want, "{arg:?}");
    }
    assert_eq!(expand(&cell, c"${1}", &[]), b"arg1");
    assert_eq!(expand(&cell, c"${0}", &[]), b"arg0");
    assert_eq!(expand(&cell, c"${*}", &[]), b"arg1 arg2");
    assert_eq!(expand(&cell, c"${@}", &[]), b"arg1 arg2");
}

#[test]
fn the_length_arm_answers_the_count_for_the_empty_name() {
    // `${#}` is the positional count (bash's `$#`), and it stays rc 0 under
    // `set -u` because the empty-name guard runs before the nounset bail (an
    // `UnboundVariable` with no name names nothing, STYLE §4.7). With no
    // positionals the count is `0`, which keeps task #107's pin.
    let cell = positional_cell();
    assert_eq!(expand(&cell, c"${#}", &[]), b"2");
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert_eq!(expand(&cell, c"${#}", &[]), b"2");
    let empty = env_cell();
    assert_eq!(expand(&empty, c"${#}", &[]), b"0");
}

#[test]
fn the_length_arm_bails_on_an_out_of_range_positional_under_nounset() {
    // Task #259 removes the nounset bail from a **bound** parameter name (bash
    // prints `set -u; set -- a b; ${#1}` at rc 0), so the remaining nounset row
    // is the out-of-range index: the shared `positional_value` bails naming the
    // index verbatim, as bash does. Without `set -u` the out-of-range index is
    // unset, so its length is `0` (POSIX 2.7.1). `${#}` is not part of this
    // family — `the_length_arm_answers_the_count_for_the_empty_name` owns it.
    let cell = positional_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let e = substitute_arg(
        &ShortCStr::from(c"${#3}"),
        &[],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"3"
    ));
    let cell = positional_cell();
    assert_eq!(expand(&cell, c"${#3}", &[]), b"0");
}

#[test]
fn the_length_arm_answers_the_drawn_length() {
    // Task #659 routes this arm through `resolve.rs::var_value`, which answers a
    // gate-claimed name from the parameter layer: `${#RANDOM}` measures the
    // **drawn** number, bash's row (measured `[5]`). The seed through the
    // production setter makes the draw fdshell's (`14187`, five digits).
    let cell = env_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.set_var(
            ShortCStr::from(c"RANDOM"),
            ImportedStr::shell(ShortCStr::from(c"5")),
        );
    }
    assert_eq!(expand(&cell, c"${#RANDOM}", &[]), b"5");
}

#[test]
fn the_length_arm_overflow_index_keeps_the_too_large_bail() {
    // Task #259 routes a digit run through the shared `positional_value`, so an
    // overflowing index keeps the pinned `TooLarge` bail (LESSONS "A digit run
    // that overflows keeps the pinned `TooLarge` bail"): rc 1 where bash is rc
    // 0 — the accepted divergence the value arm already carries.
    let cell = positional_cell();
    let e = substitute_arg(
        &ShortCStr::from(c"${#99999999999999999999}"),
        &[],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(e.current_context(), ResolveError::TooLarge));
}

fn positional_cell() -> ForkCell<ShellState> {
    positional_cell_with_n(3)
}

/// The bash model: `$0` is the program name (`arg0`, a parameter of its own)
/// and `$1..` are the deque (`arg1..arg(n-1)`), so `$#` is `n - 1`.
fn positional_cell_with_n(n: usize) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    let mut positional: alloc::collections::VecDeque<ImportedStr> =
        alloc::collections::VecDeque::new();
    for i in 1..n {
        positional.push_back(ImportedStr::shell(match i {
            1 => ShortCStr::from(c"arg1"),
            2 => ShortCStr::from(c"arg2"),
            3 => ShortCStr::from(c"arg3"),
            4 => ShortCStr::from(c"arg4"),
            5 => ShortCStr::from(c"arg5"),
            6 => ShortCStr::from(c"arg6"),
            7 => ShortCStr::from(c"arg7"),
            8 => ShortCStr::from(c"arg8"),
            9 => ShortCStr::from(c"arg9"),
            10 => ShortCStr::from(c"arg10"),
            11 => ShortCStr::from(c"arg11"),
            12 => ShortCStr::from(c"arg12"),
            13 => ShortCStr::from(c"arg13"),
            14 => ShortCStr::from(c"arg14"),
            15 => ShortCStr::from(c"arg15"),
            16 => ShortCStr::from(c"arg16"),
            17 => ShortCStr::from(c"arg17"),
            18 => ShortCStr::from(c"arg18"),
            19 => ShortCStr::from(c"arg19"),
            _ => ShortCStr::from(c"argx"),
        }));
    }
    {
        let mut state = cell.borrow_mut().unwrap();
        state.set_program_name(ImportedStr::shell(ShortCStr::from(c"arg0")));
        state.set_positional(positional);
    }
    cell
}

/// A positional cell whose values are single **letters** (`a`, `b`, …), so
/// index 1 is `a` and index 10 is `j`: a one-digit-plus-literal reading (`a0`)
/// can never be mistaken for the index reading (`j`). `positional_cell_with_n`'s
/// `arg{i}` values print `arg10` under *both* readings, so a row built on them
/// measures nothing (task #762).
fn positional_cell_with_letters(n: usize) -> ForkCell<ShellState> {
    static LETTERS: [&core::ffi::CStr; 26] = [
        c"a", c"b", c"c", c"d", c"e", c"f", c"g", c"h", c"i", c"j", c"k", c"l", c"m", c"n", c"o",
        c"p", c"q", c"r", c"s", c"t", c"u", c"v", c"w", c"x", c"y", c"z",
    ];
    let cell = ForkCell::new(ShellState::new());
    let positional: alloc::collections::VecDeque<ImportedStr> = LETTERS
        .iter()
        .cycle()
        .take(n.saturating_sub(1))
        .map(|&letter| ImportedStr::shell(ShortCStr::from(letter)))
        .collect();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.set_program_name(ImportedStr::shell(ShortCStr::from(c"arg0")));
        state.set_positional(positional);
    }
    cell
}

#[test]
fn dollar_hash_returns_positional_count() {
    let cell = positional_cell();
    let arg = ShortCStr::from(c"$#");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"2");
}

#[test]
fn dollar_hash_empty_positional() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(VecDeque::new());
    let arg = ShortCStr::from(c"$#");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"0");
}

#[test]
fn dollar_at_expands_positional() {
    let cell = positional_cell();
    let arg = ShortCStr::from(c"$@");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"arg1 arg2");
}

#[test]
fn dollar_star_expands_positional() {
    let cell = positional_cell();
    let arg = ShortCStr::from(c"$*");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"arg1 arg2");
}

/// Task #795: the braced `${@}`/`${*}` on the **argument** surface reach the arm
/// the bare spellings use (`at_star::braced_arm` → `modes::args_arm`), so the
/// word's field list is the positional word list — a quoted `"${@}"` cuts on the
/// boundaries the arm records, an unquoted one on the `IFS` byte the join pushes
/// (bash 5.3.20: `printf "[%s]" "${@}"` over `a b` is `[a][b]`, and the D1 join
/// answered `[a b]`). The rows run `word_fields`, the pre-glob half of the
/// argument pipeline, so they are the field lists the splitter produced.
#[test]
fn braced_dollar_at_fields_are_the_positional_word_list() {
    let cell = positional_cell_with_letters(3);
    let at = ShortCStr::from(c"${@}");
    assert_eq!(
        colon_field_texts(&cell, &at, &[Quoted; 4], &[], true),
        vec![b"a".to_vec(), b"b".to_vec()],
        "the quoted spelling keeps one field per positional"
    );
    assert_eq!(
        colon_field_texts(&cell, &at, &[Unquoted; 4], &[], false),
        vec![b"a".to_vec(), b"b".to_vec()],
        "the unquoted spelling's join is the splitter's to cut"
    );
    // `$*` keeps its join: the quoted word stores it whole, the unquoted one
    // splits on the `IFS` byte the join pushed.
    let star = ShortCStr::from(c"${*}");
    assert_eq!(
        colon_field_texts(&cell, &star, &[Quoted; 4], &[], true),
        vec![b"a b".to_vec()]
    );
    assert_eq!(
        colon_field_texts(&cell, &star, &[Unquoted; 4], &[], false),
        vec![b"a".to_vec(), b"b".to_vec()]
    );
}

#[test]
fn dollar_at_single_positional() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"only"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let arg = ShortCStr::from(c"$@");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"only");
}

#[test]
fn dollar_at_empty_positional() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(VecDeque::new());
    let arg = ShortCStr::from(c"$@");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn dollar_zero_is_program_name() {
    let cell = positional_cell();
    let arg = ShortCStr::from(c"$0");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"arg0");
}

#[test]
fn dollar_one_is_first_positional() {
    let cell = positional_cell();
    let arg = ShortCStr::from(c"$1");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"arg1");
}

#[test]
fn dollar_zero_survives_nounset() {
    // `$0` is always bound (bash: `set -u; echo $0` prints the program name).
    let cell = positional_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let arg = ShortCStr::from(c"$0");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"arg0");
}

#[test]
fn nounset_positional_one_past_the_end_names_the_index() {
    // 3 parameters means `$#` = 2: `$3` is the first out-of-range index and
    // bash names it verbatim (`3: unbound variable`).
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let arg = ShortCStr::from(c"$3");
    let mut cache = HashMap::new();
    let e = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var }
            if var.as_bytes().unwrap() == b"3".as_slice()
    ));
}

#[test]
fn dollar_n_is_third_positional() {
    let cell = positional_cell();
    let arg = ShortCStr::from(c"$2");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"arg2");
}

#[test]
fn dollar_n_out_of_range_is_empty() {
    let cell = positional_cell();
    let arg = ShortCStr::from(c"$9");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn dollar_positional_in_text() {
    let cell = positional_cell();
    let arg = ShortCStr::from(c"$0-$1-$2");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"arg0-arg1-arg2");
}

/// Task #762: an unbraced `$N` is **one digit** — `$10` is `${1}0`, never
/// positional 10. The cell binds single letters so the two readings differ
/// (`a0` vs `j`); the braced row beside it is the control that the **braced**
/// path still collects its whole body.
#[test]
fn dollar_multi_digit_is_one_digit_plus_a_literal() {
    let cell = positional_cell_with_letters(20);
    let mut cache = HashMap::new();
    let arg = ShortCStr::from(c"$10");
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a0");
    let braced = ShortCStr::from(c"${10}");
    let (res, _) = substitute_arg(&braced, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"j");
}

/// The same rule inside a larger word: every `$` reference takes one digit and
/// the bytes after it are literals, so `$1-$10-$19` over `a..s` is `a-a0-a9`.
/// The braced control is `a-j-s`.
#[test]
fn dollar_multi_digit_in_text_is_one_digit_plus_literals() {
    let cell = positional_cell_with_letters(20);
    let mut cache = HashMap::new();
    let arg = ShortCStr::from(c"$1-$10-$19");
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a-a0-a9");
    let braced = ShortCStr::from(c"${1}-${10}-${19}");
    let (res, _) = substitute_arg(&braced, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a-j-s");
}

#[test]
fn percent_fallback_rows_at_the_end_of_the_text_are_literal() {
    // The folded arm's fallback: a `%` that opens no name pushes the literal
    // `%` and consumes nothing, **at the end of the word** as inside it. These
    // rows are the pins of the byte class the deleted arm-guard used to state
    // — a non-name byte after `%` reaches `collect_name`, stops it at the
    // empty name, and the empty name is bound by no path.
    let cell = dummy_cell();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let expand = |arg: &'static core::ffi::CStr, cache: &mut HashMap<ShortCStr, ExportedFd>| {
        substitute_arg(&ShortCStr::from(arg), &[], &[], cache, &cell)
            .unwrap()
            .0
            .as_bytes()
            .unwrap()
            .to_vec()
    };
    assert_eq!(expand(c"%", &mut cache), b"%");
    assert_eq!(expand(c"a%", &mut cache), b"a%");
    assert_eq!(expand(c"%-", &mut cache), b"%-");
    assert_eq!(expand(c"%-b", &mut cache), b"%-b");
    assert_eq!(expand(c"a%-", &mut cache), b"a%-");
}

#[test]
fn percent_double_percent_stays_literal() {
    // Task #155: the shell has no `%%` escape — both bytes reach argv so the
    // `printf` builtin can interpret its own `%%` (bash prints `a%b` here).
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"a%%b");
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a%%b");
}

#[test]
fn percent_double_percent_keeps_the_quote_mask() {
    // The mask invariant of the literal `%`: one byte consumed, one byte
    // written, so `realign` pads 1:1 and the quoted bits stay parallel.
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"a%%b");
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let (res, mask) = substitute_arg(
        &arg,
        &[Quoted, Quoted, Quoted, Quoted],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a%%b");
    assert_eq!(mask, vec![Quoted; 4]);
}

#[test]
fn percent_triple_percent_is_three_lits() {
    let cell = dummy_cell();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let expand = |arg: &'static core::ffi::CStr, cache: &mut HashMap<ShortCStr, ExportedFd>| {
        substitute_arg(&ShortCStr::from(arg), &[], &[], cache, &cell)
            .unwrap()
            .0
            .as_bytes()
            .unwrap()
            .to_vec()
    };
    assert_eq!(expand(c"%%%", &mut cache), b"%%%");
    // The `?` arm keeps its literal fallback when `?` is unbound.
    assert_eq!(expand(c"%%?", &mut cache), b"%%?");
}

#[test]
fn percent_double_percent_before_a_name_is_literal() {
    // Unbound `o`: nothing substitutes, all three bytes are literal.
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"%%o");
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"%%o");
}

#[test]
fn percent_double_percent_with_bound_fd_substitutes_the_second_name() {
    // Accepted divergence pinned for task #155: with fd `o` bound the second
    // `%` starts a name lookup, so `%%o` becomes `%<fdnum>` (bash prints
    // `%o`). Task #252 owns the quoting gate that would fix it.
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    let fd = dev_null.as_raw();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"o"), fdvar(dev_null));
    let arg = ShortCStr::from(c"%%o");
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    let bytes = res.as_bytes().unwrap().to_vec();
    assert_eq!(bytes, format!("%{fd}").as_bytes());
}

#[test]
fn percent_escaped_percent_with_bound_fd_is_literal() {
    // POSIX #4.1 outside quotes: `\%` protects the `%`, so the arm never runs
    // and the bound fd `s` is not substituted. The escaped byte is masked
    // quoted, the following name bytes keep their own (unquoted) bits.
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"s"), fdvar(dev_null));
    let arg = ShortCStr::from(c"\\%s");
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let (res, mask) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"%s");
    assert_eq!(mask, vec![Quoted, Unquoted]);
}

#[test]
fn percent_single_percent_unknown_fd_is_literal() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"%unknown_fd");
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"%unknown_fd");
}

#[test]
fn percent_fd_cache_hit_returns_same_value() {
    let cell = ForkCell::new(ShellState::new());
    // Open /dev/null to get a real FD (should be fd 3 after stdin/stdout/stderr)
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"testfd"), fdvar(dev_null));

    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();

    // First call — renders the fd variable's own number (this is the process
    // that owns the fd table, so no `dup` and nothing cached; task #503)
    let arg1 = ShortCStr::from(c"%testfd");
    let (res1, _) = substitute_arg(&arg1, &[], &[], &mut cache, &cell).unwrap();

    // Second call — same number, so the test's equality rows still hold
    let arg2 = ShortCStr::from(c"%testfd");
    let (res2, _) = substitute_arg(&arg2, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res1.as_bytes().unwrap(), res2.as_bytes().unwrap());

    // Third call with surrounding text — the same number again
    let arg3 = ShortCStr::from(c"prefix-%testfd-suffix");
    let (res3, _) = substitute_arg(&arg3, &[], &[], &mut cache, &cell).unwrap();
    let fd_str = alloc::string::String::from_utf8_lossy(res1.as_bytes().unwrap());
    let expected = format!("prefix-{fd_str}-suffix");
    assert_eq!(res3.as_bytes().unwrap(), expected.as_bytes());

    // The cache is the forked child's; in this process it stays empty because
    // no export `dup` was created (the `dup` is what the leak rode on).
    assert!(cache.is_empty());
}

/// In the process that owns the fd variables, `%name` renders the fd variable's
/// **own** number and opens no descriptor (task #503): `dup`/`ExportedFd`
/// belongs to the after-fork, pre-`exec` window (STYLE §5.6), so a parent-side
/// `dup` leaked one descriptor per evaluation — unbounded toward `EMFILE` — and
/// every later `exec` inherited it.
#[test]
fn the_shell_process_renders_the_fd_variable_s_own_number() {
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    let own = dev_null.as_raw();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"testfd"), fdvar(dev_null));

    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let arg = ShortCStr::from(c"%testfd");
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();

    assert_eq!(res.as_bytes().unwrap(), format!("{own}").as_bytes());
    assert!(cache.is_empty(), "no descriptor was created to memoise");
}

/// The bug's minimal test at the substitution layer: two evaluations of one
/// `%fd` word — each with a fresh cache, as separate assignments have — must
/// give byte-identical text (task #503).
#[test]
fn two_evaluations_of_one_percent_word_agree() {
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    let own = dev_null.as_raw();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"rd"), fdvar(dev_null));

    let arg = ShortCStr::from(c"x %rd");
    let mut cache_a: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let mut cache_b: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let (a, _) = substitute_arg(&arg, &[], &[], &mut cache_a, &cell).unwrap();
    let (b, _) = substitute_arg(&arg, &[], &[], &mut cache_b, &cell).unwrap();

    assert_eq!(a.as_bytes().unwrap(), b.as_bytes().unwrap());
    assert_eq!(a.as_bytes().unwrap(), format!("x {own}").as_bytes());
    assert!(cache_a.is_empty() && cache_b.is_empty());
}

/// The other side of the new guard: a `fork()`ed child still renders a fresh
/// `dup` and caches it — that number is what survives the child's `exec`
/// (STYLE §5.6, README "Passing file descriptors to a subprocess"). The state is
/// built in the **parent**, so the child's `state.shell_pid` is the parent's pid
/// and it takes the forked branch (task #503).
#[test]
fn in_a_forked_child_the_name_still_names_a_dup() {
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    let own = dev_null.as_raw();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"testfd"), fdvar(dev_null));

    in_child(|| {
        let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
        let arg = ShortCStr::from(c"%testfd");
        let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
        let text = core::str::from_utf8(res.as_bytes().unwrap()).unwrap();
        assert_ne!(
            text.parse::<i32>().unwrap(),
            own,
            "a forked child names a fresh dup, not the fd variable's own number"
        );
        assert!(cache.contains_key(&ShortCStr::from(c"testfd")));
    });
}

#[test]
fn percent_leading_underscore_name_resolves() {
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"_fd"), fdvar(dev_null));
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let arg = ShortCStr::from(c"%_fd");
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert!(res.as_bytes().unwrap().iter().all(|b| b.is_ascii_digit()));
}

#[test]
fn percent_hyphen_after_percent_is_literal() {
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"-testfd"), fdvar(dev_null));
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let arg = ShortCStr::from(c"%-testfd");
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"%-testfd");
}

// Mutant-catching tests for substitute.rs (MISSED 25-31)
#[test]
fn dollar_at_fq_true_expands_separate_args() {
    // Regression: quoted "$@" must expand to separate arguments (not joined)
    // With fq=true and "$@": correct → one word per positional (N elements)
    // Bug (before fix): fq was always false, so "$@" joined args into 1 element
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"arg0", c"arg1", c"arg2"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Quoted, Quoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].as_bytes().unwrap(), b"arg0");
    assert_eq!(result[1].as_bytes().unwrap(), b"arg1");
    assert_eq!(result[2].as_bytes().unwrap(), b"arg2");
}

#[test]
fn dollar_at_unquoted_splits_on_ifs() {
    // Unquoted $@: each positional is word-split on IFS separately.
    // "a b" splits into "a" "b", "c" stays → 3 fields.
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"a b", c"c"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Unquoted, Unquoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert_eq!(result[1].as_bytes().unwrap(), b"b");
    assert_eq!(result[2].as_bytes().unwrap(), b"c");
}

#[test]
fn dollar_star_fq_true_joins_positional() {
    // Quoted "$*": one word joined by the first IFS byte (space by default).
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"arg0", c"arg1"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let args = alloc::vec![ShortCStr::from(c"$*")];
    let args_mask = alloc::vec![alloc::vec![Quoted, Quoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"arg0 arg1");
}

#[test]
fn dollar_at_unquoted_custom_ifs_splits_per_positional() {
    // IFS=":": each positional is split on ":" separately; an injected space
    // join would leave "a b" intact and fail this test.
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = c":".into();
        state.set_positional(
            [c"a:b", c"c d"]
                .into_iter()
                .map(ShortCStr::from)
                .map(ImportedStr::shell)
                .collect(),
        );
    }
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Unquoted, Unquoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert_eq!(result[1].as_bytes().unwrap(), b"b");
    assert_eq!(result[2].as_bytes().unwrap(), b"c d");
}

#[test]
fn dollar_at_unquoted_empty_ifs_keeps_positionals_separate() {
    // Empty IFS disables splitting; positionals must not be joined into one word.
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = ShortCStr::new();
        state.set_positional(
            [c"a b", c"c"]
                .into_iter()
                .map(ShortCStr::from)
                .map(ImportedStr::shell)
                .collect(),
        );
    }
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Unquoted, Unquoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].as_bytes().unwrap(), b"a b");
    assert_eq!(result[1].as_bytes().unwrap(), b"c");
}

#[test]
fn dollar_star_unquoted_custom_ifs_splits_per_positional() {
    // Unquoted $* behaves like $@: per-positional IFS splitting.
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = c":".into();
        state.set_positional(
            [c"a:b"]
                .into_iter()
                .map(ShortCStr::from)
                .map(ImportedStr::shell)
                .collect(),
        );
    }
    let args = alloc::vec![ShortCStr::from(c"$*")];
    let args_mask = alloc::vec![alloc::vec![Unquoted, Unquoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert_eq!(result[1].as_bytes().unwrap(), b"b");
}

#[test]
fn dollar_star_quoted_custom_ifs_joins_with_first_ifs_byte() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = c":".into();
        state.set_positional(
            [c"a", c"b"]
                .into_iter()
                .map(ShortCStr::from)
                .map(ImportedStr::shell)
                .collect(),
        );
    }
    let args = alloc::vec![ShortCStr::from(c"$*")];
    let args_mask = alloc::vec![alloc::vec![Quoted, Quoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"a:b");
}

#[test]
fn dollar_star_quoted_empty_ifs_joins_with_nothing() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = ShortCStr::new();
        state.set_positional(
            [c"a", c"b"]
                .into_iter()
                .map(ShortCStr::from)
                .map(ImportedStr::shell)
                .collect(),
        );
    }
    let args = alloc::vec![ShortCStr::from(c"$*")];
    let args_mask = alloc::vec![alloc::vec![Quoted, Quoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"ab");
}

#[test]
fn unquoted_var_with_spaces_splits_on_ifs() {
    let cell = dummy_cell();
    let args = alloc::vec![ShortCStr::from(c"$multi_word")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 11]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].as_bytes().unwrap(), b"two");
    assert_eq!(result[1].as_bytes().unwrap(), b"words");
}

#[test]
fn quoted_var_with_spaces_does_not_split() {
    let cell = dummy_cell();
    let args = alloc::vec![ShortCStr::from(c"$multi_word")];
    let args_mask = alloc::vec![alloc::vec![Quoted; 11]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"two words");
}

#[test]
fn literal_arg_with_fq_true_not_routed_to_positional() {
    // A || mutant would route non-$@/$* FQ args into expand_positional_word
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"arg0", c"arg1"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let args = alloc::vec![ShortCStr::from(c"hello")];
    let args_mask = alloc::vec![alloc::vec![Quoted; 5]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"hello");
}

#[test]
fn positional_join_has_spaces_between() {
    // Default IFS: separator is its first byte, a space.
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"a", c"b", c"c"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let state = cell.borrow().unwrap();
    let result = super::positional::positional_join(&state.positional, &state.ifs).unwrap();
    assert_eq!(result.as_bytes().unwrap(), b"a b c");
}

#[test]
fn expand_positional_word_quoted_at_pushes_all_positional() {
    // Quoted "$@": one word per positional, unsplit.
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"arg0", c"arg1", c"arg2"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let result = super::positional::expand_positional_word(false, true, &cell).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].0.as_bytes().unwrap(), b"arg0");
    assert_eq!(result[1].0.as_bytes().unwrap(), b"arg1");
    assert_eq!(result[2].0.as_bytes().unwrap(), b"arg2");
}

#[test]
fn positional_join_single_element_no_space() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"only"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let state = cell.borrow().unwrap();
    let result = super::positional::positional_join(&state.positional, &state.ifs).unwrap();
    assert_eq!(result.as_bytes().unwrap(), b"only");
}

fn empty_masked_positional_cell() -> ForkCell<ShellState> {
    // Positionals `a "" b` (bash: `set -- a "" b`).
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"a", c"", c"b"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    cell
}

#[test]
fn empty_quoted_arg_is_one_empty_word() {
    // An empty mask only arises from quoted material: `""` is one empty word.
    let cell = dummy_cell();
    let args = alloc::vec![ShortCStr::from(c"")];
    let args_mask = alloc::vec![alloc::vec![]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

// A word that performed no expansion is one field (task #133, POSIX 2.6.5):
// its own bytes are never split on `IFS`.
#[test]
fn literal_word_with_ifs_byte_is_one_word() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c",");
    let args = alloc::vec![ShortCStr::from(c"a,b")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 3]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"a,b");
}

#[test]
fn expansion_with_space_still_splits_on_default_ifs() {
    // `x="a b"; set -- $x` — bash: two positionals. Guard: the gate
    // suppresses the splitting of unexpanded words, not the splitting of an
    // expansion's own whitespace. This is also the case that the
    // `out.len() != arg.len()` proxy flips: the expansion has exactly the raw
    // word's length (3 bytes) and must still split.
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"x"), is_(c"a b"));
    let args = alloc::vec![ShortCStr::from(c"$x")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 2]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert_eq!(result[1].as_bytes().unwrap(), b"b");
}

// The `expanded` flag must be tracked, not inferred from the text: these two
// words have an expansion of exactly the raw word's length and go both ways.
#[test]
fn equal_length_expansion_of_comma_splits_to_one_empty_word() {
    // `IFS=,; a=,; set -- $a` — bash: one empty positional.
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = ShortCStr::from(c",");
        state.strings.insert(ShortCStr::from(c"a"), is_(c","));
    }
    let args = alloc::vec![ShortCStr::from(c"$a")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 2]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

#[test]
fn equal_length_expansion_of_delimited_pair_splits_to_one_word() {
    // `IFS=,; a=b,; set -- $a` — bash: one positional `b` (the delimiter at
    // the end of the expansion produces no trailing empty field). A
    // byte-comparison `expanded` proxy would call this word unexpanded
    // (3 bytes in, 1 byte out of the same length as the raw `b,`) and keep
    // the raw text whole: `b,`.
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = ShortCStr::from(c",");
        state.strings.insert(ShortCStr::from(c"a"), is_(c"b,"));
    }
    let args = alloc::vec![ShortCStr::from(c"$a")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 2]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"b");
}

#[test]
fn quoted_dollar_at_keeps_empty_positional() {
    // Quoted "$@": one word per positional, empty ones included.
    let cell = empty_masked_positional_cell();
    let result = super::positional::expand_positional_word(false, true, &cell).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].0.as_bytes().unwrap(), b"a");
    assert!(result[1].0.is_empty());
    assert_eq!(result[2].0.as_bytes().unwrap(), b"b");
}

#[test]
fn unquoted_dollar_at_drops_empty_positional() {
    // Unquoted $@: each positional is IFS-split separately; an empty one
    // contributes no words (bash: `set -- a "" b; set -- $@` → `$#` = 2).
    let cell = empty_masked_positional_cell();
    let result = super::positional::expand_positional_word(false, false, &cell).unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].0.as_bytes().unwrap(), b"a");
    assert_eq!(result[1].0.as_bytes().unwrap(), b"b");
}

fn ifs_positional_cell(ifs: &str, positionals: &[&str]) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = ShortCStr::from_vec(ifs.as_bytes().to_vec()).unwrap();
        state.set_positional(
            positionals
                .iter()
                .map(|p| ImportedStr::shell(ShortCStr::from_vec(p.as_bytes().to_vec()).unwrap()))
                .collect(),
        );
    }
    cell
}

fn unquoted_positional_fields(
    is_star: bool,
    cell: &ForkCell<ShellState>,
) -> Vec<alloc::string::String> {
    super::positional::expand_positional_word(is_star, false, cell)
        .unwrap()
        .into_iter()
        .map(|(word, _)| {
            core::str::from_utf8(word.as_bytes().unwrap())
                .unwrap()
                .to_owned()
        })
        .collect()
}

/// Unquoted `$@` with an `IFS` of no whitespace byte (task #906): a
/// non-final empty (or delimiter-trailing) positional keeps its field,
/// because the split runs once over the boundary-carrying join. A final
/// empty positional still vanishes, and a single expansion's trailing
/// delimiter stays trimmed (the `v="a,"` guard, pinned end to end).
#[test]
fn unquoted_dollar_at_keeps_non_final_empty_positionals_without_whitespace_ifs() {
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["", "a"])),
        vec!["".to_owned(), "a".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["a", "", "b"])),
        vec!["a".to_owned(), "".to_owned(), "b".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["a,", "b"])),
        vec!["a".to_owned(), "".to_owned(), "b".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["", "", "b"])),
        vec!["".to_owned(), "".to_owned(), "b".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &[",,", "b"])),
        vec!["".to_owned(), "".to_owned(), "".to_owned(), "b".to_owned()]
    );
    // A trailing `,` positional is the final one: its leading empty
    // field survives, its trailing one does not (bash `#=2`).
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["a", ","])),
        vec!["a".to_owned(), "".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["", ""])),
        vec!["".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["a", ""])),
        vec!["a".to_owned()]
    );
    // Whitespace in `IFS` keeps the per-positional split: the empty
    // positional vanishes (bash's rule, pinned above too).
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(" ,", &["a", "", "b"])),
        vec!["a".to_owned(), "b".to_owned()]
    );
    // An empty `IFS` disables splitting: positionals stay separate.
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell("", &["", "a"])),
        vec!["a".to_owned()]
    );
}

/// Unquoted `$*` with an `IFS` of no whitespace byte (task #906): the same
/// boundary-carrying pass as `$@` gives the same fields bash's
/// join-with-first-`IFS`-byte-then-split does on these shapes, measured
/// against bash 5.3.20 — a non-final empty keeps its field, a final
/// empty (or a lone empty) vanishes.
#[test]
fn unquoted_dollar_star_keeps_non_final_empty_positionals_without_whitespace_ifs() {
    assert_eq!(
        unquoted_positional_fields(true, &ifs_positional_cell(",", &["", "a"])),
        vec!["".to_owned(), "a".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(true, &ifs_positional_cell(",", &["a", "", "b"])),
        vec!["a".to_owned(), "".to_owned(), "b".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(true, &ifs_positional_cell(",", &[",,", "b"])),
        vec!["".to_owned(), "".to_owned(), "".to_owned(), "b".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(true, &ifs_positional_cell(",", &["a,", "b"])),
        vec!["a".to_owned(), "".to_owned(), "b".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(true, &ifs_positional_cell(",", &["a", ""])),
        vec!["a".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(true, &ifs_positional_cell(",", &[""])),
        Vec::<alloc::string::String>::new()
    );
}

/// The `v="a,"` guard at the unit level: a single expansion's trailing
/// delimiter produces no field — only a *following* positional (a boundary)
/// re-materialises it.
#[test]
fn unquoted_dollar_at_trailing_delimiter_needs_a_following_positional() {
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["a,"])),
        vec!["a".to_owned()]
    );
    assert_eq!(
        unquoted_positional_fields(false, &ifs_positional_cell(",", &["a,", "b,"])),
        vec!["a".to_owned(), "".to_owned(), "b".to_owned()]
    );
}

#[test]
fn quoted_dollar_star_joins_empty_element_with_two_separators() {
    // Quoted "$*" over `a "" b` joins with the IFS byte between every pair:
    // `a` + ` ` + `` + ` ` + `b` = `a  b` (bash).
    let cell = empty_masked_positional_cell();
    let args = alloc::vec![ShortCStr::from(c"$*")];
    let args_mask = alloc::vec![alloc::vec![Quoted, Quoted]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"a  b");
}

// Quoted-empty words with a runtime-empty expansion (task #76): a word whose
// raw span contained quotes but whose IFS split produced no fields is one
// empty word, as in bash.
#[test]
fn quoted_empty_cmd_subst_is_one_empty_word() {
    // `""$(true)`: the quoted part contributes no bytes; the expansion is
    // empty, so the word must survive as one empty word.
    let cell = dummy_cell();
    let args = alloc::vec![ShortCStr::from(c"$(true)")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 7]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

#[test]
fn unquoted_empty_cmd_subst_is_no_words() {
    // Guard: without quotes in the word, an empty expansion vanishes.
    let cell = dummy_cell();
    let args = alloc::vec![ShortCStr::from(c"$(true)")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 7]];
    let result = super::substitute_args(&args, &args_mask, &[], &[], &cell).unwrap();
    assert!(result.is_empty());
}

/// The quoted-empty rule belongs at **field** level, before pathname expansion
/// (task #278): `"$x"zzz*` with an empty `x` *does* yield a field (`zzz*`), so
/// no empty word is synthesized for it, and `nullglob` then deletes the
/// unmatched pattern — bash: `$#` = 0. Splitting `substitute_args` into
/// `word_fields` + the caller's glob moved the rule off its post-glob check,
/// which used to pad exactly this word to one empty argument (`$#` = 1).
#[test]
fn quoted_word_deleted_by_nullglob_yields_no_argument() {
    let cell = dummy_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NULLGLOB;
    // `quoted_len` is the quoted prefix (`"${empty}"`, `"$(true)"`), the rest
    // is the unquoted pattern that follows it.
    for (word, quoted_len) in [(c"${empty}zzz*", 8usize), (c"$(true)zzz*", 7)] {
        let text = ShortCStr::from(word);
        let pattern_len = text.as_bytes().unwrap().len() - quoted_len;
        let mut mask = vec![Quoted; quoted_len];
        mask.extend(vec![Unquoted; pattern_len]);
        let result = super::substitute_args(
            &alloc::vec![text],
            &alloc::vec![mask],
            &[],
            &alloc::vec![true],
            &cell,
        )
        .unwrap();
        assert!(result.is_empty(), "{word:?} → {result:?}");
    }
}

#[test]
fn mixed_quoting_empty_expansion_keeps_empty_word() {
    // `a ""$(true) b`: the flag vector must map to the right words — only the
    // middle one is quoted, so only it may gain the empty word.
    let cell = dummy_cell();
    let args = alloc::vec![
        ShortCStr::from(c"a"),
        ShortCStr::from(c"$(true)"),
        ShortCStr::from(c"b"),
    ];
    let args_mask = alloc::vec![
        alloc::vec![Unquoted],
        alloc::vec![Unquoted; 7],
        alloc::vec![Unquoted],
    ];
    let args_quoted = alloc::vec![false, true, false];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert!(result[1].is_empty());
    assert_eq!(result[2].as_bytes().unwrap(), b"b");
}

#[test]
fn quoted_dollar_at_no_positionals_is_one_empty_word() {
    // `""$@` with no positionals: bash keeps one empty word.
    let cell = ForkCell::new(ShellState::new());
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Unquoted, Unquoted]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

#[test]
fn quoted_dollar_at_single_empty_positional_is_one_empty_word() {
    // `set -- ""; set -- ""$@`: the empty positional re-splits to nothing,
    // but the quoted word keeps one empty word.
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c""]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Unquoted, Unquoted]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

#[test]
fn quoted_dollar_at_nonempty_positionals_not_padded() {
    // Guard: `""$@` over `a b` yields `a b` — no empty word is synthesized
    // when the expansion produced words.
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"a", c"b"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Unquoted, Unquoted]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert_eq!(result[1].as_bytes().unwrap(), b"b");
}

// The fully quoted whole-word `$@` is the exception to the quoted-empty rule
// (task #219): bash's `"$@"` *is* the positional word list, so an empty
// deque is no word at all. The discriminator is the quote mask, never the
// per-word `quoted` flag — the empty-deque triple `"$@"`, `"$*"` and `""$@`
// must all be pinned for the fix to mean anything.
#[test]
fn fully_quoted_dollar_at_with_no_positionals_is_no_words() {
    // `set --; set -- "$@"` — bash: `$#` = 0.
    let cell = ForkCell::new(ShellState::new());
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Quoted, Quoted]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert!(result.is_empty(), "an empty deque yields no words");
}

#[test]
fn fully_quoted_dollar_star_with_no_positionals_is_one_empty_word() {
    // `set --; set -- "$*"` — bash: `$#` = 1: the join path's single word is
    // empty but present, so the suppression above must not zero it.
    let cell = ForkCell::new(ShellState::new());
    let args = alloc::vec![ShortCStr::from(c"$*")];
    let args_mask = alloc::vec![alloc::vec![Quoted, Quoted]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

#[test]
fn fully_quoted_dollar_at_keeps_empty_positional_words() {
    // `set -- a "" b; set -- "$@"` — bash: `$#` = 3. Guard: the suppression
    // runs after the push loop, so positional words — empty ones included —
    // are never dropped by it.
    let cell = empty_masked_positional_cell();
    let args = alloc::vec![ShortCStr::from(c"$@")];
    let args_mask = alloc::vec![alloc::vec![Quoted, Quoted]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert!(result[1].is_empty());
    assert_eq!(result[2].as_bytes().unwrap(), b"b");
}

/// Task #854: the braced whole-word spellings take the same fast path as the
/// bare ones, so the empty-deque contract holds for them too — `"${@}"` with
/// no positionals is no word at all, `"${*}"` its single empty word, and an
/// empty positional is kept by the braced `[@]` form.
#[test]
fn fully_quoted_braced_dollar_at_with_no_positionals_is_no_words() {
    let cell = ForkCell::new(ShellState::new());
    let args = alloc::vec![ShortCStr::from(c"${@}")];
    let args_mask = alloc::vec![alloc::vec![Quoted; 4]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert!(result.is_empty(), "an empty deque yields no words");
}

#[test]
fn fully_quoted_braced_dollar_star_with_no_positionals_is_one_empty_word() {
    let cell = ForkCell::new(ShellState::new());
    let args = alloc::vec![ShortCStr::from(c"${*}")];
    let args_mask = alloc::vec![alloc::vec![Quoted; 4]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

#[test]
fn fully_quoted_braced_dollar_at_keeps_empty_positional_words() {
    let cell = empty_masked_positional_cell();
    let args = alloc::vec![ShortCStr::from(c"${@}")];
    let args_mask = alloc::vec![alloc::vec![Quoted; 4]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert!(result[1].is_empty());
    assert_eq!(result[2].as_bytes().unwrap(), b"b");
}

#[test]
fn partially_quoted_braced_dollar_at_with_no_positionals_is_one_empty_word() {
    // `""${@}`: the word carried quotes but `fq` is false (all-Unquoted
    // mask), so the quoted-empty rule still fires — exactly as for `""$@`.
    let cell = ForkCell::new(ShellState::new());
    let args = alloc::vec![ShortCStr::from(c"${@}")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 4]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

/// Task #854's detector: the bare spelling keeps its `>= 2` region guard and
/// the braced one needs the whole word in one region — a break after the `$`
/// (`"$"@`) or inside `${…}` falls through to the generic path — and only
/// exact `@`/`*` contents qualify.
#[test]
fn whole_word_detects_only_bare_and_braced_positionals_in_one_region() {
    use crate::mask::MaskBit::QuotedStart;
    let w = super::positional::whole_word;
    let word = |s: &'static core::ffi::CStr| ShortCStr::from(s);
    assert_eq!(w(&word(c"$@"), &[QuotedStart, Quoted]), Some(false));
    assert_eq!(w(&word(c"$*"), &[QuotedStart, Quoted]), Some(true));
    assert_eq!(w(&word(c"$@"), &[QuotedStart, Unquoted]), None);
    assert_eq!(
        w(&word(c"${@}"), &[QuotedStart, Quoted, Quoted, Quoted]),
        Some(false)
    );
    assert_eq!(
        w(&word(c"${*}"), &[QuotedStart, Quoted, Quoted, Quoted]),
        Some(true)
    );
    assert_eq!(w(&word(c"${@}"), &[Unquoted; 4]), Some(false));
    // A region break after the `$` or inside the braces falls through.
    assert_eq!(
        w(&word(c"${@}"), &[QuotedStart, Unquoted, Unquoted, Unquoted]),
        None
    );
    assert_eq!(
        w(&word(c"${@}"), &[QuotedStart, Quoted, QuotedStart, Quoted]),
        None
    );
    // Glued or other contents are not whole-word positionals.
    assert_eq!(w(&word(c"x${@}"), &[Quoted; 5]), None);
    assert_eq!(w(&word(c"${#@}"), &[Quoted; 5]), None);
    assert_eq!(w(&word(c"${@#pat}"), &[Quoted; 8]), None);
    // An empty mask carries no region information, so the run is unbounded
    // (the mask-independent padding rule) and the braced word qualifies.
    assert_eq!(w(&word(c"${@}"), &[]), Some(false));
}

#[test]
fn quoted_whitespace_only_expansion_is_one_empty_word() {
    // `""$(echo "  ")` with the default IFS: two spaces split to zero fields,
    // so the quoted word is one empty word.
    let cell = dummy_cell();
    let args = alloc::vec![ShortCStr::from(c"$(echo \"  \")")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 12]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert!(result[0].is_empty());
}

#[test]
fn quoted_whitespace_only_expansion_empty_ifs_keeps_spaces() {
    // With `IFS=`, the same word splits to one field `  ` and stays that.
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().ifs = ShortCStr::new();
    let args = alloc::vec![ShortCStr::from(c"$(echo \"  \")")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 12]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].as_bytes().unwrap(), b"  ");
}

#[test]
fn quoted_multiword_expansion_still_splits() {
    // `""$(echo "a b")`: the expansion produces words, so they are kept as-is.
    let cell = dummy_cell();
    let args = alloc::vec![ShortCStr::from(c"$(echo \"a b\")")];
    let args_mask = alloc::vec![alloc::vec![Unquoted; 13]];
    let args_quoted = alloc::vec![true];
    let result = super::substitute_args(&args, &args_mask, &[], &args_quoted, &cell).unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].as_bytes().unwrap(), b"a");
    assert_eq!(result[1].as_bytes().unwrap(), b"b");
}

// Mutant-catching tests for substitute/paren.rs
#[test]
fn paren_single_level_expr() {
    let mut peek = Counting::new(b"echo hi)".iter().copied());
    let res = super::paren::read_paren_expr(&mut peek).unwrap();
    assert_eq!(res, b"echo hi".as_slice());
}

#[test]
fn paren_nested_expr_keeps_all_levels() {
    // depth += 1 mutant (-=, *=) truncates or corrupts nested captures.
    // Input mirrors what arg.rs passes: outer `$(` already consumed, so the
    // byte sequence ends with the `)` closing that outer level.
    let input = b"(a(b(c))d))";
    let mut peek = Counting::new(input.iter().copied());
    let res = super::paren::read_paren_expr(&mut peek).unwrap();
    assert_eq!(res, b"(a(b(c))d)");
}

#[test]
fn paren_empty_inner() {
    let mut peek = Counting::new(b")".iter().copied());
    let res = super::paren::read_paren_expr(&mut peek).unwrap();
    assert!(res.is_empty());
}

#[test]
fn paren_unclosed_is_error() {
    let mut peek = Counting::new(b"abc".iter().copied());
    let res = super::paren::read_paren_expr(&mut peek);
    assert!(matches!(
        res.unwrap_err().current_context(),
        crate::error::resolve::ResolveError::UnclosedParen
    ));
}

#[test]
fn paren_paren_in_quotes_is_data() {
    let mut peek = Counting::new(b"echo \"a)b\")".iter().copied());
    let res = super::paren::read_paren_expr(&mut peek).unwrap();
    assert_eq!(res, b"echo \"a)b\"".as_slice());
}

#[test]
fn paren_open_paren_in_quotes_is_data() {
    let mut peek = Counting::new(b"a\"(b)c\")".iter().copied());
    let res = super::paren::read_paren_expr(&mut peek).unwrap();
    assert_eq!(res, b"a\"(b)c\"".as_slice());
}

#[test]
fn paren_escaped_quote_in_quotes_is_data() {
    let mut peek = Counting::new(b"echo \"a\\\"b)\")".iter().copied());
    let res = super::paren::read_paren_expr(&mut peek).unwrap();
    assert_eq!(res, b"echo \"a\\\"b)\"".as_slice());
}

#[test]
fn paren_unclosed_quote_is_error() {
    let mut peek = Counting::new(b"echo \"a".iter().copied());
    let res = super::paren::read_paren_expr(&mut peek);
    assert!(matches!(
        res.unwrap_err().current_context(),
        crate::error::resolve::ResolveError::UnclosedParen
    ));
}

#[test]
fn paren_trailing_escape_in_quotes_is_error() {
    let mut peek = Counting::new(b"echo \"a\\".iter().copied());
    let res = super::paren::read_paren_expr(&mut peek);
    assert!(matches!(
        res.unwrap_err().current_context(),
        crate::error::resolve::ResolveError::UnclosedParen
    ));
}

#[test]
fn dollar_paren_arith_unclosed_is_error() {
    // `$((` routes to the arithmetic body scan (depth 2), which needs both
    // closing parens; a missing one is `UnclosedParen`, not a command
    // substitution.
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"$((1+1");
    let mut cache = HashMap::new();
    let res = substitute_arg(&arg, &[], &[], &mut cache, &cell);
    assert!(matches!(
        res.unwrap_err().current_context(),
        crate::error::resolve::ResolveError::UnclosedParen
    ));
}

#[test]
fn dollar_underscore_expands_to_last_arg_var() {
    let cell = dummy_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"_"), is_(c"lastword"));
    let arg = ShortCStr::from(c"a $_ b");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"a lastword b");
}

#[test]
fn dollar_underscore_unset_is_empty() {
    // An unset `_` expands to empty, like every other parameter — it needs a
    // pristine environ without an inherited `_`, so reuse env_cell's
    // cleared-environ setup.
    let cell = env_cell();
    let arg = ShortCStr::from(c"[$_]");
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"[]");
}

// Quote-mask propagation: copied bytes keep their bit, expansion inherits
// the trigger byte's bit.
#[test]
fn copied_bytes_keep_unquoted_mask() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"hello");
    let mut cache = HashMap::new();
    let (res, mask) = substitute_arg(&arg, &[Unquoted; 5], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"hello");
    assert_eq!(mask, vec![Unquoted; 5]);
}

#[test]
fn expansion_inherits_trigger_mask_bit() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"x$multi_word");
    let mut cache = HashMap::new();
    let mask = vec![
        Unquoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted,
        Quoted,
    ];
    let (res, mask_out) = substitute_arg(&arg, &mask, &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"xtwo words");
    assert_eq!(
        mask_out,
        vec![
            Unquoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted, Quoted
        ]
    );
}

#[test]
fn unquoted_expansion_yields_unprotected_mask() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"x$multi_word");
    let mut cache = HashMap::new();
    let (res, mask_out) = substitute_arg(&arg, &[], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"xtwo words");
    assert!(mask_out.iter().copied().all(|b| !b.quoted()));
}

// Mask-index alignment: substitution helpers consume several input bytes
// (the variable name, the paren body); later original bytes must keep their
// own mask bit, not the bit of the byte the helper stopped at.
#[test]
fn backslash_escape_keeps_mask_alignment() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"\\\\ab");
    let mut cache = HashMap::new();
    let (res, mask_out) = substitute_arg(
        &arg,
        &[Quoted, Quoted, Unquoted, Unquoted],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"\\ab");
    assert_eq!(mask_out, vec![Quoted, Unquoted, Unquoted]);
}

#[test]
fn dollar_escape_keeps_mask_alignment() {
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"\\$ab");
    let mut cache = HashMap::new();
    let (res, mask_out) = substitute_arg(
        &arg,
        &[Quoted, Quoted, Unquoted, Unquoted],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"$ab");
    assert_eq!(mask_out, vec![Quoted, Unquoted, Unquoted]);
}

#[test]
fn backslash_plain_char_keeps_mask_alignment() {
    // A backslash before a non-special char is kept and consumes no extra
    // byte; later bytes keep their own mask bits, not a shifted index.
    let cell = dummy_cell();
    let arg = ShortCStr::from(c"\\ab");
    let mut cache = HashMap::new();
    let (res, mask_out) =
        substitute_arg(&arg, &[Quoted, Unquoted, Unquoted], &[], &mut cache, &cell).unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"\\ab");
    assert_eq!(mask_out, vec![Quoted, Unquoted, Unquoted]);
}

#[test]
fn var_name_consumption_keeps_mask_alignment() {
    // The name `v` is consumed by the substitution; the trailing `:` must
    // keep its own (unquoted) bit, not the name's quoted bit. `v` is bound so
    // the expansion has bytes to align: an unset name expands to nothing and
    // asserts nothing about the trailing byte's bit.
    let cell = dummy_cell();
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(c"v"), is_(c"W"));
    let arg = ShortCStr::from(c"x$v:");
    let mut cache = HashMap::new();
    let (res, mask_out) = substitute_arg(
        &arg,
        &[Unquoted, Quoted, Quoted, Unquoted],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"xW:");
    assert_eq!(mask_out, vec![Unquoted, Quoted, Unquoted]);
}

#[test]
fn percent_expansion_inherits_trigger_mask_bit() {
    // Task #252: the arm runs only for an **unquoted** trigger byte, so the
    // bit an expansion inherits is the unquoted one; the pin keeps the
    // inheritance mechanism on the spelling the arm can actually run.
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"_fd"), fdvar(dev_null));
    let arg = ShortCStr::from(c"a%_fd");
    let mut cache = HashMap::new();
    let (res, mask_out) = substitute_arg(
        &arg,
        &[Unquoted, Unquoted, Unquoted, Unquoted, Unquoted],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    assert!(
        res.as_bytes()
            .unwrap()
            .iter()
            .all(|b| b.is_ascii_digit() || *b == b'a')
    );
    assert!(
        mask_out
            .iter()
            .enumerate()
            .all(|(i, b)| i == 0 || !b.quoted())
    );
}

#[test]
fn a_quoted_percent_with_bound_fd_stays_literal() {
    // Task #252's decision: the `%` arm is gated on the trigger byte's mask
    // bit, so a quoted `%name` with the fd **bound** stays the literal text —
    // bash, which has no fd namespace, prints `%_fd` and fdshell now agrees.
    // The unquoted spelling still substitutes (the row below, bash-measured
    // by task #252: `echo "[%s]"` is `[%s]` where the old build printed the
    // fd number).
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"_fd"), fdvar(dev_null));
    let arg = ShortCStr::from(c"a%_fd");
    let (res, mask_out, expanded) = expand_marked(&cell, &arg, &[Quoted; 5], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a%_fd");
    assert_eq!(mask_out, vec![Quoted; 5]);
    assert!(!expanded, "a quoted `%` runs no arm");
    let (res, _, expanded) = expand_marked(&cell, &arg, &[Unquoted; 5], &[]);
    let bytes = res.as_bytes().unwrap();
    assert!(
        bytes.first() == Some(&b'a')
            && bytes.len() > 1
            && bytes[1..].iter().all(|b| b.is_ascii_digit()),
        "an unquoted `%name` with the fd bound still substitutes, got {bytes:?}"
    );
    assert!(expanded, "the arm ran on the unquoted trigger");
}

// --- the `#`/`##`/`%`/`%%` pattern operators (task #106) ---

use super::param_op::{Anchor, ParamOp, Spelling, split_operator};

/// `split_operator` on a braced body, as bytes (the scan is positional). The
/// empty mask reads every byte unquoted, which is what a bare body is.
fn scan(body: &'static core::ffi::CStr) -> Option<(Vec<u8>, ParamOp, Vec<u8>)> {
    let (name, op, word) = split_operator(&ShortCStr::from(body), &[], 0)?;
    Some((
        name.as_bytes().unwrap().to_vec(),
        op,
        word.as_bytes().unwrap().to_vec(),
    ))
}

/// Expand `arg` with the `mask` (parallel to the word text) against `cell`.
fn expand(cell: &ForkCell<ShellState>, arg: &'static core::ffi::CStr, mask: &[MaskBit]) -> Vec<u8> {
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(&ShortCStr::from(arg), mask, &[], &mut cache, cell).unwrap();
    res.as_bytes().unwrap().to_vec()
}

fn bind(
    cell: &ForkCell<ShellState>,
    name: &'static core::ffi::CStr,
    value: &'static core::ffi::CStr,
) {
    cell.borrow_mut()
        .unwrap()
        .strings
        .insert(ShortCStr::from(name), is_(value));
}

#[test]
fn pattern_operator_scan_is_positional() {
    use ParamOp::{
        Alternate, Assign, Default, Error, LongestPrefix, LongestSuffix, ShortestPrefix,
        ShortestSuffix, Substring,
    };
    use Spelling::{Bare, Colon};
    let b = |s: &'static core::ffi::CStr| ShortCStr::from(s).as_bytes().unwrap().to_vec();
    assert_eq!(scan(c"v#a"), Some((b(c"v"), ShortestPrefix, b(c"a"))));
    assert_eq!(scan(c"v##a"), Some((b(c"v"), LongestPrefix, b(c"a"))));
    assert_eq!(scan(c"v%a"), Some((b(c"v"), ShortestSuffix, b(c"a"))));
    assert_eq!(scan(c"v%%a"), Some((b(c"v"), LongestSuffix, b(c"a"))));
    // The operator byte at the body end is an operator with the empty pattern.
    assert_eq!(scan(c"v#"), Some((b(c"v"), ShortestPrefix, b(c""))));
    // The first operator byte wins, so the colon after `#` is pattern content.
    assert_eq!(scan(c"v#a:"), Some((b(c"v"), ShortestPrefix, b(c"a:"))));
    assert_eq!(scan(c"v:-x#y"), Some((b(c"v"), Default(Colon), b(c"x#y"))));
    // A `:` followed by a byte outside the four arm bytes is the substring
    // marker (task #175), and the marker's whole width is its own byte — so the
    // `#` here is body, not a pattern operator (bash agrees).
    assert_eq!(scan(c"v:a#b"), Some((b(c"v"), Substring, b(c"a#b"))));
    assert_eq!(scan(c"v:1"), Some((b(c"v"), Substring, b(c"1"))));
    assert_eq!(scan(c"v:1:2"), Some((b(c"v"), Substring, b(c"1:2"))));
    assert_eq!(scan(c"v:=a"), Some((b(c"v"), Assign(Colon), b(c"a"))));
    // A bare operator byte wins over the `#` behind it: `${v+a#y}` is the `+`
    // arm with the word `a#y` (bash), and the pattern bytes it eats are lost.
    assert_eq!(scan(c"v+a#y"), Some((b(c"v"), Alternate(Bare), b(c"a#y"))));
    // A `#`/`%` at index 0 gives the empty name, and a `:` with nothing behind
    // it opens nothing. Neither reaches a dispatch with an operator: the empty
    // scan name never reaches a dispatch at all — brace.rs resolves the whole
    // content as the parameter name (pinned by scan_empty_name_resolves_the_content) —
    // and `v:` and `:1` read as names (bash rejects both: `bad substitution`).
    assert_eq!(scan(c"#x"), Some((b(c""), ShortestPrefix, b(c"x"))));
    assert_eq!(scan(c"%x"), Some((b(c""), ShortestSuffix, b(c"x"))));
    assert_eq!(scan(c"v:"), None);
    assert_eq!(scan(c":1"), None);
    // The first `:` of the body is the offset/length separator's **owner** — the
    // marker — so `a` is the offset and `:-w` the length, not the colon arm (bash).
    assert_eq!(scan(c"v:a:-w"), Some((b(c"v"), Substring, b(c"a:-w"))));
    // A `:` at index 0 has no name in front of it, so it opens no operator and
    // the scan moves on — and one byte later all four arm bytes catch it, each as
    // the **bare** arm, so `:-x`, `:+x`, `:=x` and `:?x` all read as the name `:`
    // with the word (bash rejects that name outright: `bad substitution`, rc 1).
    // The index-0 guard itself is pinned in
    // scan_reads_both_spellings_of_the_four_arms.
    assert_eq!(scan(c":-x"), Some((b(c":"), Default(Bare), b(c"x"))));
    assert_eq!(scan(c":+x"), Some((b(c":"), Alternate(Bare), b(c"x"))));
    assert_eq!(scan(c":=x"), Some((b(c":"), Assign(Bare), b(c"x"))));
    assert_eq!(scan(c":?x"), Some((b(c":"), Error(Bare), b(c"x"))));
}

/// The substitution family is the doubled-byte family's fourth member
/// (`/`/`//`, task #289), so it splits like `^`/`,`/`~` do: the operator byte
/// with a name in front, the rest of the body the word. The precedence stays
/// positional, so a `#` before the `/` keeps the **strip** reading and the
/// `/` behind it is pattern content.
#[test]
fn subst_operators_split_the_body_both_spellings() {
    use ParamOp::{ShortestPrefix, Subst};
    let b = |s: &'static core::ffi::CStr| ShortCStr::from(s).as_bytes().unwrap().to_vec();
    assert_eq!(
        scan(c"v/a/X"),
        Some((b(c"v"), Subst(false, None), b(c"a/X")))
    );
    assert_eq!(
        scan(c"v//a/X"),
        Some((b(c"v"), Subst(true, None), b(c"a/X")))
    );
    // The operator byte at the body end is an operator with the empty word.
    assert_eq!(scan(c"v/"), Some((b(c"v"), Subst(false, None), b(c""))));
    assert_eq!(scan(c"v//"), Some((b(c"v"), Subst(true, None), b(c""))));
    // A body with no separator is all pattern, so the replacement is empty and
    // the match is deleted (bash `v=abc; ${v/a}` → `bc`).
    assert_eq!(scan(c"v/a"), Some((b(c"v"), Subst(false, None), b(c"a"))));
    // The precedence is positional: `#` first wins, so `${v#a/b}` is the strip
    // form with the pattern `a/b` (bash agrees).
    assert_eq!(scan(c"v#a/b"), Some((b(c"v"), ShortestPrefix, b(c"a/b"))));
    // A `/` at index 0 opens nothing, but the scan moves on and one byte later
    // the next `/` opens with the degenerate name `/a` — bash rejects `${/a/b}`
    // (`bad substitution`, rc 1), fdshell keeps the degenerate-name reading.
    assert_eq!(scan(c"/a/b"), Some((b(c"/a"), Subst(false, None), b(c"b"))));
    // A subscript's bytes belong to the name, so the operator fires on the byte
    // after the matching `]`.
    assert_eq!(
        scan(c"a[0]/x/Y"),
        Some((b(c"a[0]"), Subst(false, None), b(c"x/Y")))
    );
}

/// The anchored spellings `${v/#pat/rep}` and `${v/%pat/rep}` (bash 5.2+, task
/// #746): the anchor byte sits **behind** the operator slash, so it joins the
/// operator's width and the word starts behind it. `//` never anchors — `%c` is
/// the pattern there — and a second `#` is pattern content, because the anchor
/// is one byte.
#[test]
fn the_anchored_forms_take_their_anchor_from_the_operator() {
    use Anchor::{Prefix, Suffix};
    use ParamOp::{ShortestPrefix, Subst};
    let b = |s: &'static core::ffi::CStr| ShortCStr::from(s).as_bytes().unwrap().to_vec();
    assert_eq!(
        scan(c"v/#a/X"),
        Some((b(c"v"), Subst(false, Some(Prefix)), b(c"a/X")))
    );
    assert_eq!(
        scan(c"v/%c/X"),
        Some((b(c"v"), Subst(false, Some(Suffix)), b(c"c/X")))
    );
    // The empty pattern behind the anchor: the body `/X` splits at its own
    // separator, so the pattern is empty and the replacement inserts.
    assert_eq!(
        scan(c"v/#/X"),
        Some((b(c"v"), Subst(false, Some(Prefix)), b(c"/X")))
    );
    // No anchor behind `//`: `%c` is the every-match spelling's pattern.
    assert_eq!(
        scan(c"v//%c/X"),
        Some((b(c"v"), Subst(true, None), b(c"%c/X")))
    );
    // The anchor is one byte, so a second `#` is pattern content (`#a`).
    assert_eq!(
        scan(c"v/##a/X"),
        Some((b(c"v"), Subst(false, Some(Prefix)), b(c"#a/X")))
    );
    // The strip family keeps its positional precedence: the `#` **before** the
    // slash wins, so `a/X` is the pattern (bash agrees: `abc`).
    assert_eq!(scan(c"v#a/X"), Some((b(c"v"), ShortestPrefix, b(c"a/X"))));
}

#[test]
fn scan_reads_both_spellings_of_the_four_arms() {
    // One table for the family: each arm appears twice, and the spelling decides
    // only the operator's byte width (bash reads `${v-a}` as the name `v` with
    // the `-` arm and the word `a`, exactly as it reads `${v:-a}`).
    use ParamOp::{Alternate, Assign, Default, Error};
    use Spelling::{Bare, Colon};
    let b = |s: &'static core::ffi::CStr| ShortCStr::from(s).as_bytes().unwrap().to_vec();
    assert_eq!(scan(c"v:-a"), Some((b(c"v"), Default(Colon), b(c"a"))));
    assert_eq!(scan(c"v-a"), Some((b(c"v"), Default(Bare), b(c"a"))));
    assert_eq!(scan(c"v:=a"), Some((b(c"v"), Assign(Colon), b(c"a"))));
    assert_eq!(scan(c"v=a"), Some((b(c"v"), Assign(Bare), b(c"a"))));
    assert_eq!(scan(c"v:+a"), Some((b(c"v"), Alternate(Colon), b(c"a"))));
    assert_eq!(scan(c"v+a"), Some((b(c"v"), Alternate(Bare), b(c"a"))));
    assert_eq!(scan(c"v:?a"), Some((b(c"v"), Error(Colon), b(c"a"))));
    assert_eq!(scan(c"v?a"), Some((b(c"v"), Error(Bare), b(c"a"))));
    // The index-0 guard, spelled twice: an operator byte with no name in front of
    // it opens nothing, so the content stays a name (task #383's kill pin).
    assert_eq!(scan(c"?x"), None);
    assert_eq!(scan(c"-x"), None);
    assert_eq!(scan(c"+x"), None);
    assert_eq!(scan(c"=x"), None);
    // A subscript's bytes belong to the name, so no operator hides inside one;
    // the scan resumes after the matching `]`, and an unclosed `[` ends it.
    assert_eq!(scan(c"a[-1]"), None);
    assert_eq!(scan(c"a[1-z"), None);
    assert_eq!(scan(c"a[1]-z"), Some((b(c"a[1]"), Default(Bare), b(c"z"))));
    // An operator byte *inside* a subscript is the subscript's, not the scan's:
    // the arm fires only on the one after the matching `]`.
    assert_eq!(
        scan(c"a[x-]-z"),
        Some((b(c"a[x-]"), Default(Bare), b(c"z")))
    );
    assert_eq!(
        scan(c"a[@]:-w"),
        Some((b(c"a[@]"), Default(Colon), b(c"w")))
    );
}

/// A `#` or `?` at index 1 **behind a leading `!`** is the indirect name's own
/// byte, not an operator (task #260): bash reads `${!#}` as the argc
/// indirection, `${!?}` as `$?`'s target and `${!##a}` as `${!#}` plus the short
/// `#` arm. The word-carrying bytes at index 1 keep opening with the name `!`,
/// which is the parameter `$!` itself (task #742). A `%` at index 1 behind `!`
/// opens the suffix arm on the parameter `!` itself (task #784), so `${!%a}` /
/// `${!%%a}` read as name `!` with the pattern — the only index-1 byte the
/// guard no longer keeps as a name byte.
#[test]
fn scan_keeps_the_indirect_name_bytes_behind_a_bang() {
    use ParamOp::{Default, LongestSuffix, ShortestPrefix, ShortestSuffix};
    use Spelling::{Bare, Colon};
    let b = |s: &'static core::ffi::CStr| ShortCStr::from(s).as_bytes().unwrap().to_vec();
    // The byte is the name's: no operator opens, so the content reads as the
    // indirect reference the `!` dispatch resolves.
    assert_eq!(scan(c"!#"), None);
    assert_eq!(scan(c"!?"), None);
    assert_eq!(scan(c"!#a"), None);
    // `%` opens the suffix arm on the name `!`: short and long forms, with
    // and without a word (task #784).
    assert_eq!(scan(c"!%a"), Some((b(c"!"), ShortestSuffix, b(c"a"))));
    assert_eq!(scan(c"!%%a"), Some((b(c"!"), LongestSuffix, b(c"a"))));
    assert_eq!(scan(c"!%"), Some((b(c"!"), ShortestSuffix, b(c""))));
    assert_eq!(scan(c"!%%"), Some((b(c"!"), LongestSuffix, b(c""))));
    // A doubled `#` keeps its own reading: `${!##a}` is the name `!#` with the
    // **short** `#` arm (bash).
    assert_eq!(scan(c"!##a"), Some((b(c"!#"), ShortestPrefix, b(c"a"))));
    // The word-carrying bytes are untouched: the name `!` still opens them —
    // and the name itself resolves as the parameter `$!` (task #742), the value
    // rows live in `degenerate_name_is_the_parameter_itself`.
    assert_eq!(scan(c"!:-z"), Some((b(c"!"), Default(Colon), b(c"z"))));
    assert_eq!(scan(c"!-q"), Some((b(c"!"), Default(Bare), b(c"q"))));
}

#[test]
fn pattern_operators_strip_the_anchored_match() {
    let cell = dummy_cell();
    bind(&cell, c"v", c"abcabc");
    let m = &[Unquoted; 8];
    assert_eq!(expand(&cell, c"${v#a}", m), b"bcabc");
    assert_eq!(expand(&cell, c"${v##a}", m), b"bcabc");
    // Shortest `a*c` = `abc`, longest = the whole value.
    assert_eq!(expand(&cell, c"${v#a*c}", m), b"abc");
    assert_eq!(expand(&cell, c"${v##a*c}", m), b"");
    assert_eq!(expand(&cell, c"${v%?}", m), b"abcab");
    assert_eq!(expand(&cell, c"${v%%abc}", m), b"abc");
}

#[test]
fn pattern_direction_and_bounds() {
    // `#`/`%` direction on a value that starts and ends with `a`, and the
    // longest-star bounds that take the whole value (`n - k` suffix slice).
    let cell = dummy_cell();
    bind(&cell, c"v", c"abca");
    let m = &[Unquoted; 9];
    assert_eq!(expand(&cell, c"${v#a}", m), b"bca");
    assert_eq!(expand(&cell, c"${v%a}", m), b"abc");
    assert_eq!(expand(&cell, c"${v##a*}", m), b"");
    assert_eq!(expand(&cell, c"${v%%*a}", m), b"");
    bind(&cell, c"s", c"aXbXc");
    assert_eq!(expand(&cell, c"${s#*X}", m), b"bXc");
    assert_eq!(expand(&cell, c"${s##*X}", m), b"c");
    assert_eq!(expand(&cell, c"${s%X*}", m), b"aXb");
    assert_eq!(expand(&cell, c"${s%%X*}", m), b"a");
}

#[test]
fn no_match_and_empty_pattern_leave_the_value_whole() {
    let cell = dummy_cell();
    bind(&cell, c"v", c"abcabc");
    let m = &[Unquoted; 7];
    assert_eq!(expand(&cell, c"${v#z}", m), b"abcabc");
    assert_eq!(expand(&cell, c"${v#}", m), b"abcabc");
    assert_eq!(expand(&cell, c"${v#[]}", m), b"abcabc");
    // An unclosed `[` is a literal byte, so nothing matches.
    assert_eq!(expand(&cell, c"${v#[a}", m), b"abcabc");
    assert_eq!(expand(&cell, c"${v#*x}", m), b"abcabc");
}

#[test]
fn word_pattern_has_no_dot_rule() {
    // A leading `*` may consume a leading `.` (no FNM_PERIOD in a word pattern).
    let cell = dummy_cell();
    bind(&cell, c"d", c".abc");
    assert_eq!(expand(&cell, c"${d#*c}", &[Unquoted; 7]), b"");
    assert_eq!(expand(&cell, c"${d#c*}", &[Unquoted; 7]), b".abc");
    assert_eq!(expand(&cell, c"${d#.*}", &[Unquoted; 7]), b"abc");
}

#[test]
fn bracket_ranges_and_negation_in_a_pattern() {
    let cell = dummy_cell();
    bind(&cell, c"v", c"abcabc");
    let m = &[Unquoted; 10];
    assert_eq!(expand(&cell, c"${v#[ab]*}", m), b"bcabc");
    assert_eq!(expand(&cell, c"${v#[a-b]*}", m), b"bcabc");
    assert_eq!(expand(&cell, c"${v#[!b]*}", m), b"bcabc");
    assert_eq!(expand(&cell, c"${v#[a-c]bc}", m), b"abc");
}

#[test]
fn quoted_pattern_bytes_are_literal_by_the_mask() {
    // A masked pattern byte is literal, so a quoted `*` matches nothing.
    let cell = dummy_cell();
    bind(&cell, c"v", c"abcabc");
    assert_eq!(expand(&cell, c"${v#*c}", &[Unquoted; 7]), b"abc");
    assert_eq!(expand(&cell, c"${v#*c}", &[Quoted; 7]), b"abcabc");
    // The mask slice is the pattern's own bytes: the first pattern byte quoted
    // and the second live (`${v#"a"b}` strips `ab`). The tokenizer strips the
    // `"` bytes, so the word text is `${v#ab}` with the `a` bit set.
    assert_eq!(
        expand(
            &cell,
            c"${v#ab}",
            &[
                Unquoted, Unquoted, Unquoted, Unquoted, Quoted, Unquoted, Unquoted
            ]
        ),
        b"cabc"
    );
    // A quoted `[` is a literal byte, not a bracket opening (`${v#"["a]}`).
    assert_eq!(
        expand(
            &cell,
            c"${v#[a]}",
            &[
                Unquoted, Unquoted, Unquoted, Unquoted, Quoted, Unquoted, Unquoted
            ]
        ),
        b"abcabc"
    );
}

#[test]
fn mask_shorter_than_the_pattern_pads_unquoted() {
    // The mask is parallel to the word text; a mask that stops before the
    // pattern pads the pattern bytes as unquoted, so the star stays live.
    let cell = dummy_cell();
    bind(&cell, c"v", c"abcx");
    assert_eq!(
        expand(&cell, c"${v#*x}", &[Unquoted, Unquoted, Unquoted]),
        b""
    );
    assert_eq!(expand(&cell, c"${v#*x}", &[Quoted, Quoted, Quoted]), b"");
}

#[test]
fn word_offset_positions_the_pattern_mask() {
    // `${v##*x}` has two operator bytes, so its pattern mask starts one byte
    // later than `${v#*x}`: the same mask bit is the `*` of the short operator
    // and the second `#` of the long one.
    let cell = dummy_cell();
    bind(&cell, c"v", c"abcx");
    // `$` `{` `v` `#` `#` `*` `x` `}` — the bit set at index 4.
    let quoted_at_4 = [
        Unquoted, Unquoted, Unquoted, Unquoted, Quoted, Unquoted, Unquoted, Unquoted,
    ];
    // The short operator reads mask[4] = its `*`: quoted, so the pattern is
    // literal bytes and nothing matches.
    assert_eq!(expand(&cell, c"${v#*x}", &quoted_at_4[0..7]), b"abcx");
    // The long operator reads mask[5] = its `*`: unquoted, so `*x` strips the
    // whole value.
    assert_eq!(expand(&cell, c"${v##*x}", &quoted_at_4), b"");
}

#[test]
fn indirect_name_with_a_pattern() {
    let cell = dummy_cell();
    bind(&cell, c"ind", c"v");
    bind(&cell, c"v", c"abcabc");
    let m = &[Unquoted; 10];
    assert_eq!(expand(&cell, c"${!ind#a}", m), b"bcabc");
    assert_eq!(expand(&cell, c"${!ind%bc}", m), b"abca");
    assert_eq!(expand(&cell, c"${!ind}", m), b"abcabc");
}

#[test]
fn pattern_arm_expands_an_unset_parameter_to_empty() {
    let cell = env_cell();
    assert_eq!(expand(&cell, c"${undef#q}", &[Unquoted; 8]), b"");
    assert_eq!(expand(&cell, c"${undef%%*}", &[Unquoted; 9]), b"");
    // The colon family keeps its nounset exemption: its word supplies the value.
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let mut cache = HashMap::new();
    let (res, _) = substitute_arg(
        &ShortCStr::from(c"${undef:-x}"),
        &[Unquoted; 10],
        &[],
        &mut cache,
        &cell,
    )
    .unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"x");
}

#[test]
fn nounset_bails_a_pattern_parameter() {
    let cell = env_cell();
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let e = substitute_arg(
        &ShortCStr::from(c"${undef#q}"),
        &[Unquoted; 8],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"undef"
    ));
    // An unbound indirect name keeps bash's `nope: invalid indirect expansion`,
    // and a bound indirect name whose target is unbound reports the `!` body.
    let e = substitute_arg(
        &ShortCStr::from(c"${!nope#a}"),
        &[Unquoted; 9],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::InvalidIndirect { var } if var.as_bytes().unwrap() == b"nope"
    ));
    bind(&cell, c"p", c"n");
    let e = substitute_arg(
        &ShortCStr::from(c"${!p#a}"),
        &[Unquoted; 7],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"!p"
    ));
}

#[test]
fn indirect_empty_target_with_a_pattern_errors() {
    // `empty` is bound to the empty string, so it names a target that is not a
    // name either: the pattern family takes the same `InvalidVariableName` bail
    // as every other face (task #260).
    let cell = dummy_cell();
    let e = substitute_arg(
        &ShortCStr::from(c"${!empty#a}"),
        &[Unquoted; 9],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::InvalidVariableName { var } if var.is_empty()
    ));
}

#[test]
fn scan_empty_name_resolves_the_content() {
    // A pattern operator at index 0 (`${%x}`, `${%x#y}`) leaves the scan name
    // empty, so the braced content is read as the parameter name: an unset
    // parameter expands to empty at rc 0, and under `set -u` the message names
    // the content (`%x: unbound variable`), never an empty name (STYLE §4.7).
    let cell = env_cell();
    assert_eq!(expand(&cell, c"${%x}", &[Unquoted; 5]), b"");
    assert_eq!(expand(&cell, c"${%x#y}", &[Unquoted; 7]), b"");
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let cases: [(&'static core::ffi::CStr, &[u8]); 2] = [(c"${%x}", b"%x"), (c"${%x#y}", b"%x#y")];
    for (arg, want) in cases {
        let e = substitute_arg(
            &ShortCStr::from(arg),
            &[Unquoted; 8],
            &[],
            &mut HashMap::new(),
            &cell,
        )
        .unwrap_err();
        assert!(matches!(
            e.current_context(),
            ResolveError::UnboundVariable { var }
                if var.as_bytes().unwrap() == want
        ));
    }
    // `set -u` keeps `${}` literal and the length arm's rc-0 `0`; `${!}` is the
    // last background pid now (task #260), so it answers the cell's pid, not the
    // literal.
    assert_eq!(expand(&cell, c"${}", &[Unquoted; 3]), b"${}");
    assert_eq!(expand(&cell, c"${!}", &[Unquoted; 4]), b"12345");
    assert_eq!(expand(&cell, c"${#}", &[Unquoted; 3]), b"0");
}

// --- positional and special parameters inside `${…}` (task #177) ---

#[test]
fn braced_digit_name_is_the_positional() {
    // A digit run in braces is the positional, not a variable named `1`.
    let cell = positional_cell_with_n(4);
    let m = &[Unquoted; 20];
    assert_eq!(expand(&cell, c"${1}", m), b"arg1");
    assert_eq!(expand(&cell, c"${2}", m), b"arg2");
    assert_eq!(expand(&cell, c"${3}", m), b"arg3");
    // Out of range is unset (POSIX 2.6.2), as bash measures `${4}` and `${10}`.
    assert_eq!(expand(&cell, c"${4}", m), b"");
    assert_eq!(expand(&cell, c"${10}", m), b"");
    // Leading zeros parse as the same index; `0` is the program name.
    assert_eq!(expand(&cell, c"${01}", m), b"arg1");
    assert_eq!(expand(&cell, c"${001}", m), b"arg1");
    assert_eq!(expand(&cell, c"${0}", m), b"arg0");
    assert_eq!(expand(&cell, c"${00}", m), b"arg0");
    // The bare path shares `positional_value`, so the two forms cannot drift.
    assert_eq!(
        expand(&cell, c"${1}${2}$1$2${3}$3", m),
        b"arg1arg2arg1arg2arg3arg3"
    );
}

#[test]
fn braced_special_parameters_render() {
    let cell = positional_cell_with_n(4);
    cell.borrow_mut().unwrap().last_status = sys::siginfo::WaitStatus::Exited(7);
    let pid = alloc::format!("{}", cell.borrow().unwrap().shell_pid);
    let m = &[Unquoted; 8];
    assert_eq!(expand(&cell, c"${?}", m), b"7");
    assert_eq!(expand(&cell, c"${$}", m), pid.as_bytes());
    // `${@}` and `${*}` reach the `Join::Text` arm (task #743): the default
    // `IFS` is a space, so both spellings join identically to the D1 reading.
    assert_eq!(expand(&cell, c"${@}", m), b"arg1 arg2 arg3");
    assert_eq!(expand(&cell, c"${*}", m), b"arg1 arg2 arg3");
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c",");
    assert_eq!(expand(&cell, c"${*}", m), b"arg1,arg2,arg3");
    // `${-}` renders fdshell's own option flags (D2): `DEFAULTS` carries no
    // short flag, `-u` is `u`.
    assert_eq!(expand(&cell, c"${-}", m), b"");
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert_eq!(expand(&cell, c"${-}", m), b"u");
    // `${#}` in a word is the length arm (`brace.rs`), so the special reaches
    // the shared lookup directly: it is the positional count.
    let count = cell
        .borrow()
        .unwrap()
        .param_value(&ShortCStr::from(c"#"))
        .unwrap();
    assert_eq!(count.unwrap().as_bytes().unwrap(), b"3");
}

#[test]
fn braced_positional_nounset_bails_and_specials_never_do() {
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let e = substitute_arg(
        &ShortCStr::from(c"${5}"),
        &[],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"5"
    ));
    // The pattern family is nounset-checked too, and names the index (bash).
    let e = substitute_arg(
        &ShortCStr::from(c"${5#x}"),
        &[Unquoted; 6],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"5"
    ));
    // `$0` and every special are always bound: nounset never fires on them.
    for arg in [
        c"${0}", c"${#}", c"${?}", c"${$}", c"${@}", c"${*}", c"${-}",
    ] {
        assert!(
            substitute_arg(&ShortCStr::from(arg), &[], &[], &mut HashMap::new(), &cell).is_ok(),
            "{arg:?} is always bound under `set -u`"
        );
    }
    // The colon family stays exempt: its word supplies the value.
    let m = &[Unquoted; 8];
    assert_eq!(expand(&cell, c"${5:-z}", m), b"z");
    assert_eq!(expand(&cell, c"${5:+p}", m), b"");
}

/// Task #260: both sides of `${!name}` resolve through the shared parameter
/// layer — the name may be a parameter (`${!#}` is the argc indirection, `${!?}`
/// is `$?`'s target) and the target is whatever its value names (`v=1` is
/// positional 1). bash 5.3.20 measures `[c]`, `[bash]` and `[a]` for the three
/// rows on this host; the out-of-range name is an unset parameter, so its
/// nounset bail names the whole body, as bash's `!1: unbound variable` does.
#[test]
fn indirect_name_and_target_resolve_through_the_parameter_layer() {
    let cell = positional_cell_with_n(4);
    cell.borrow_mut().unwrap().last_status = sys::siginfo::WaitStatus::Exited(2);
    let m = &[Unquoted; 12];
    // `$#` is 3, so the target is positional 3; `$?` is 2, so its target is 2.
    assert_eq!(expand(&cell, c"${!#}", m), b"arg3");
    assert_eq!(expand(&cell, c"${!?}", m), b"arg2");
    bind(&cell, c"v", c"1");
    assert_eq!(expand(&cell, c"${!v}", m), b"arg1");
    // An out-of-range positional name is an unset parameter: empty at rc 0, and
    // under `set -u` the bail names the index the way the plain arm does.
    assert_eq!(expand(&cell, c"${!9}", m), b"");
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let e = substitute_arg(
        &ShortCStr::from(c"${!9}"),
        m,
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"!9"
    ));
}

#[test]
fn param_name_predicate() {
    let cell = positional_cell();
    for name in [c"1", c"0", c"01", c"12", c"#", c"?", c"$", c"@", c"*", c"-"] {
        assert!(
            cell.borrow().unwrap().is_param_name(&ShortCStr::from(name)),
            "{name:?} is a parameter name"
        );
    }
    for name in [c"", c"1x", c"-1", c"a1", c"1 ", c"#a", c"_", c"u"] {
        assert!(
            !cell.borrow().unwrap().is_param_name(&ShortCStr::from(name)),
            "{name:?} is a variable name"
        );
    }
}

#[test]
fn colon_assign_refuses_positional_and_special_targets() {
    let cell = positional_cell_with_n(3);
    let m = &[Unquoted; 9];
    // An out-of-range positional has no slot to write: bash's message, rc 1,
    // and no variable named `5` is created.
    let e = substitute_arg(
        &ShortCStr::from(c"${5:=q}"),
        m,
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::CannotAssign { var } if var.as_bytes().unwrap() == b"5"
    ));
    assert!(
        cell.borrow()
            .unwrap()
            .strings
            .get(&ShortCStr::from(c"5"))
            .is_none(),
        "the bail must leave no write behind"
    );
    // A parameter that holds a non-empty value keeps it: `:=` prints the value
    // and writes nothing (bash `${1:=q}` prints `$1`, `${@:=q}` prints `$@`).
    assert_eq!(expand(&cell, c"${1:=q}", m), b"arg1");
    assert_eq!(expand(&cell, c"${0:=q}", m), b"arg0");
    assert_eq!(expand(&cell, c"${@:=q}", m), b"arg1 arg2");
    // With no positional the value is empty, so the bail fires on `@` too.
    cell.borrow_mut()
        .unwrap()
        .set_positional(alloc::collections::VecDeque::new());
    let e = substitute_arg(
        &ShortCStr::from(c"${@:=q}"),
        m,
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::CannotAssign { var } if var.as_bytes().unwrap() == b"@"
    ));
    // A non-parameter target is not a name either, so the write face bails the
    // same validation as every other face (task #260) and writes nothing.
    bind(&cell, c"p", c"a b");
    let e = substitute_arg(
        &ShortCStr::from(c"${!p:=q}"),
        m,
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::InvalidVariableName { var } if var.as_bytes().unwrap() == b"a b"
    ));
    assert!(
        cell.borrow()
            .unwrap()
            .strings
            .get(&ShortCStr::from(c"a b"))
            .is_none(),
        "the bail must leave no write behind"
    );
}

#[test]
fn pattern_arms_strip_a_positional_value() {
    let cell = positional_cell_with_n(4);
    let m = &[Unquoted; 7];
    assert_eq!(expand(&cell, c"${1#a}", m), b"rg1");
    assert_eq!(expand(&cell, c"${1#arg}", m), b"1");
    assert_eq!(expand(&cell, c"${3%3}", m), b"arg");
    assert_eq!(expand(&cell, c"${1##*}", m), b"");
    // Mask alignment with a bound positional: the pattern mask slice of
    // `${1#a*}` starts at word index 4 (the `{` index plus the name and the
    // operator byte), so bits 4..5 are the pattern bytes. Quoted, the pattern
    // is literal and nothing strips; unquoted, the shortest prefix `a` strips.
    let quoted_pat = [
        Unquoted, Unquoted, Unquoted, Unquoted, Quoted, Quoted, Unquoted,
    ];
    assert_eq!(expand(&cell, c"${1#a*}", &quoted_pat), b"arg1");
    assert_eq!(expand(&cell, c"${1#a*}", m), b"rg1");
    assert_eq!(expand(&cell, c"${1##a*}", &[Unquoted; 7]), b"");
}

#[test]
fn braced_digit_run_too_large_keeps_the_too_large_bail() {
    // Task #762 left the **braced** path as the only one that can overflow: an
    // unbraced `$N` is one digit, so `$99999…` is `$9` (unset, empty) plus
    // literal nines and never reaches this parse. The braced path shares
    // `positional_value`, so it keeps the same bail (divergence D5: bash
    // expands the braced form to the empty string at rc 0), and
    // `tests/herestring.rs::here_string_expansion_failure_is_reported` pins it
    // through the here-string channel in that braced shape.
    let cell = positional_cell();
    let e = substitute_arg(
        &ShortCStr::from(c"${99999999999999999999}"),
        &[],
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(e.current_context(), ResolveError::TooLarge));
}

#[test]
fn braced_digit_run_never_reads_a_variable_of_the_same_name() {
    // A digit run is answered by the positional and nothing else. bash
    // `env 4=x bash -c 'set -- a b c; echo "[$4][${4}]"'` prints `[][]`: an
    // inherited variable literally named `4` is not positional 4, so the bare
    // and the braced form agree, and `:=` never writes a name `${4}` reads.
    let cell = positional_cell_with_n(4);
    bind(&cell, c"4", c"shell4");
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"4"), ShortCStr::from(c"env4")));
    let m = &[Unquoted; 20];
    // Out of range is unset (POSIX 2.6.2): empty, the entry shadowed away.
    assert_eq!(expand(&cell, c"${4}", m), b"");
    assert_eq!(expand(&cell, c"$4", m), b"");
    assert_eq!(expand(&cell, c"${4:+p}", m), b"");
    assert_eq!(expand(&cell, c"${4:-z}", m), b"z");
    assert_eq!(expand(&cell, c"${4#4}", m), b"");
    // `:=` refuses the target, so the variable named `4` keeps its value.
    let e = substitute_arg(
        &ShortCStr::from(c"${4:=q}"),
        m,
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::CannotAssign { var } if var.as_bytes().unwrap() == b"4"
    ));
    let kept = cell
        .borrow()
        .unwrap()
        .strings
        .get(&ShortCStr::from(c"4"))
        .unwrap()
        .value
        .clone();
    assert_eq!(
        kept.as_bytes().unwrap(),
        b"shell4",
        "the bail leaves no write"
    );
    // `:?` bails on the unset positional (bash `4: m`, rc 1).
    let e = substitute_arg(
        &ShortCStr::from(c"${4:?m}"),
        m,
        &[],
        &mut HashMap::new(),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::ParamNullOrNotSet { var, word }
            if var.as_bytes().unwrap() == b"4" && word.as_bytes().unwrap() == b"m"
    ));
    // `set -u` reports the out-of-range index in every checked family, never
    // the inherited variable's name.
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    for arg in [c"${4}", c"$4", c"${4#x}"] {
        let e =
            substitute_arg(&ShortCStr::from(arg), m, &[], &mut HashMap::new(), &cell).unwrap_err();
        assert!(
            matches!(
                e.current_context(),
                ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"4"
            ),
            "{arg:?} is unbound even with the inherited `4` present"
        );
    }
}

// ── task #223: a quoted expansion followed by literal text ────────────────
//
// Two bookkeeping facts compose the byte loss of `"$v"b,c`:
// * a byte a helper only peeks at must not count as consumed, or every
//   `realign` leaves `idx` one byte ahead of the mask (mask.rs's `Counting`);
// * a bare name is confined to the quote region of its trigger byte, exactly
//   as bash ends `"$v"bc` at the closing quote (`mask::region_len`).
// Every test below binds the name it probes: an unbound name expands to the
// empty string and the byte loss is invisible (LESSONS).
#[test]
fn region_len_measures_the_trigger_byte_region() {
    use crate::mask::region_len;
    assert_eq!(region_len(&[Quoted, Quoted, Unquoted, Unquoted], 0), 2);
    assert_eq!(region_len(&[Unquoted, Quoted, Quoted], 1), 2);
    assert_eq!(region_len(&[Quoted], 0), 1);
    // No bit at `from` is no information: the scan stays unbounded, which is
    // what the mask-independent callers (heredoc bodies, `case_exec`) need.
    assert_eq!(region_len(&[], 3), usize::MAX);
    // A run of equal bits is one region, so an all-quoted mask is unbounded.
    assert_eq!(region_len(&[Quoted, Quoted, Quoted], 0), 3);
}

#[test]
fn counting_ignores_peeked_bytes() {
    // `consumed` is the index of the next *unread* byte: `realign` assigns it
    // to `idx`, so a peeked byte counted at peek time desynchronizes the mask.
    let mut peek = Counting::new(b"abc".iter().copied());
    assert_eq!(peek.peek().copied(), Some(b'a'));
    assert_eq!(peek.peek().copied(), Some(b'a'));
    assert_eq!(peek.consumed(), 0);
    assert_eq!(peek.next(), Some(b'a'));
    assert_eq!(peek.consumed(), 1);
    assert_eq!(peek.next(), Some(b'b'));
    assert_eq!(peek.consumed(), 2);
    assert_eq!(peek.peek().copied(), Some(b'c'));
    assert_eq!(peek.consumed(), 2);
    assert_eq!(peek.next(), Some(b'c'));
    assert_eq!(peek.consumed(), 3);
    assert_eq!(peek.peek(), None);
    assert_eq!(peek.next(), None);
    assert_eq!(peek.consumed(), 3);
}

#[test]
fn quoted_name_stops_at_the_closing_quote() {
    // The word of `"$vb",c` is `$vb,c` with the first two bytes quoted: the
    // parameter is `v`, and the literal `b` keeps its byte and its own bit.
    // bash `IFS=,; v=q; set -- "$v"b,c` → one field `qb,c` (no byte loss).
    let cell = dummy_cell();
    bind(&cell, c"v", c"W");
    bind(&cell, c"vb", c"VB");
    let (res, mask, expanded) = expand_marked(
        &cell,
        &ShortCStr::from(c"$vb,c"),
        &[Quoted, Quoted, Unquoted, Unquoted, Unquoted],
        &[],
    );
    assert_eq!(res.as_bytes().unwrap(), b"Wb,c");
    assert_eq!(mask, vec![Quoted, Unquoted, Unquoted, Unquoted]);
    assert!(expanded);
}

#[test]
fn name_is_greedy_inside_its_quote_region() {
    // `"x$vbc"`: every name byte is inside the `$`'s region, so the greedy
    // scan keeps the whole name (bash `$vbc` is the parameter `vbc`).
    let cell = dummy_cell();
    bind(&cell, c"v", c"V");
    bind(&cell, c"vbc", c"VBC");
    assert_eq!(
        expand(&cell, c"x$vbc", &[Quoted, Quoted, Quoted, Quoted, Quoted]),
        b"xVBC"
    );
    // Crossing out of the region is what the cap forbids: `"x$v"bc` is `xVbc`.
    bind(&cell, c"vb", c"VB");
    assert_eq!(
        expand(
            &cell,
            c"x$vbc",
            &[Quoted, Quoted, Quoted, Unquoted, Unquoted, Unquoted]
        ),
        b"xVbc"
    );
}

#[test]
fn positional_digit_run_stops_at_the_closing_quote() {
    // `"$1"2` is `$1` plus the literal `2` (bash `[A2]`), not positional 12.
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"A"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    assert_eq!(expand(&cell, c"$12", &[Quoted, Quoted, Unquoted]), b"A2");
    // A word with no mask at all stays mask-independent, and the arm takes one
    // digit: this is `arg1` plus the literal `2`, which happens to **spell**
    // `arg12`. The value is a coincidence, not a greedy-run pin (task #762) —
    // the row's job is that an unbounded region still collects no second digit.
    assert_eq!(expand(&positional_cell_with_n(15), c"$12", &[]), b"arg12");
}

#[test]
fn percent_name_stops_at_the_closing_quote() {
    // `%v"b"`: the arm runs only for an unquoted trigger byte (task #252) and
    // the name is capped at the trigger's region, so the name is the one byte
    // inside the unquoted run, the quoted `b` stays a literal and follows.
    // A seeded cache entry fixes the fd number, so the bytes are exact.
    let cell = dummy_cell();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    cache.insert(ShortCStr::from(c"v"), exported_fd(1000));
    let (res, mask, expanded) = expand_marked_cached(
        &cell,
        &mut cache,
        &ShortCStr::from(c"%vb"),
        &[Unquoted, Unquoted, Quoted],
        &[],
    );
    assert_eq!(res.as_bytes().unwrap(), b"1000b");
    assert_eq!(mask, vec![Unquoted, Unquoted, Unquoted, Unquoted, Quoted]);
    assert!(expanded);
}

#[test]
fn percent_at_region_end_is_literal_and_consumes_nothing() {
    // `%"v"`: the trigger's region ends at the `%` (task #252 put the arm in
    // the unquoted region), so the name is empty, the arm is the literal `%`
    // escape and the `v` is handed to the loop as a quoted literal byte. The
    // fallback performs no substitution, so under task #252's rule it records
    // no expansion bytes either — the word stays whole.
    let cell = dummy_cell();
    let (res, mask, expanded) =
        expand_marked(&cell, &ShortCStr::from(c"%v"), &[Unquoted, Quoted], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"%v");
    assert_eq!(mask, vec![Unquoted, Quoted]);
    assert!(
        !expanded,
        "the literal fallback records nothing (task #252)"
    );
}

#[test]
fn dollar_at_region_end_is_literal() {
    // `"$"v`: the byte after `$` starts a new region, so `$` is literal and
    // nothing is consumed — the same rule the `$"…"` family member follows
    // (bash `v`, README accepted divergence). The literal `$` is arm output,
    // so the word reaches the splitter (`bare_dollar_marks_expansion` pins
    // the same reading; the literal-delimiter join is task #222).
    let cell = dummy_cell();
    bind(&cell, c"v", c"V");
    let (res, mask, expanded) =
        expand_marked(&cell, &ShortCStr::from(c"$v"), &[Quoted, Unquoted], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"$v");
    assert_eq!(mask, vec![Quoted, Unquoted]);
    assert!(expanded);
}

#[test]
fn positional_at_region_end_is_literal_and_consumes_nothing() {
    // `"$"12`: the byte after `$` starts a new region, so the digit arm obeys
    // the name arm's cap (`dollar::region_ends_at_dollar`) — no digit is consumed, the
    // `$` is literal and the digits reach the loop as literal bytes: `$12`,
    // where bash's locale translation prints `12` (the `$"…"` family, README
    // accepted divergence). The positionals are bound, so the pin measures the
    // cap and not an unset parameter.
    let cell = dummy_cell();
    cell.borrow_mut().unwrap().set_positional(
        [c"A", c"B"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let (res, mask, expanded) = expand_marked(
        &cell,
        &ShortCStr::from(c"$12"),
        &[Quoted, Unquoted, Unquoted],
        &[],
    );
    assert_eq!(res.as_bytes().unwrap(), b"$12");
    assert_eq!(mask, vec![Quoted, Unquoted, Unquoted]);
    assert!(
        expanded,
        "the `$` arm ran, so its byte reaches the splitter"
    );
    // One digit, the same cap: `"$"1` is `$1` (bash prints `$1` — parity).
    let (res, mask, expanded) =
        expand_marked(&cell, &ShortCStr::from(c"$1"), &[Quoted, Unquoted], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"$1");
    assert_eq!(mask, vec![Quoted, Unquoted]);
    assert!(expanded);
    // The cap is a **region** cap: one byte of region is enough to expand `$1`
    // and leave the literal `2` outside it (`"$1"2` is `[A2]`, bash parity).
    assert_eq!(expand(&cell, c"$12", &[Quoted, Quoted, Unquoted]), b"A2");
}

/// The arm as the pipeline runs it, handing back the full provenance.
fn expand_origin(
    cell: &ForkCell<ShellState>,
    word: &ShortCStr,
    mask: &[MaskBit],
) -> (ShortCStr, Vec<MaskBit>, Origin) {
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    substitute_arg_marked(
        word,
        mask,
        &[],
        Join::Args,
        PercentArm::Fires,
        TildeArm::Fires,
        EscapeArm::Folds,
        &mut cache,
        cell,
    )
    .unwrap()
}

fn splittable_all(origin: &Origin, len: usize) -> Vec<bool> {
    (0..len).map(|i| origin.splittable(i)).collect()
}

// Per-arm provenance (task #222): only the arm's own output bytes are
// splittable; the tilde arm records none, and the gaps around every span
// are literal.
#[test]
fn tilde_arm_records_no_splittable_bytes() {
    let cell = dummy_cell();
    let (res, _mask, origin) = expand_origin(&cell, &ShortCStr::from(c"~"), &[]);
    let home = std::env::var("HOME").unwrap();
    assert_eq!(res.as_bytes().unwrap(), home.as_bytes());
    assert!(splittable_all(&origin, res.len()).iter().all(|&s| !s));
}

#[test]
fn expansion_arms_record_only_their_output() {
    let cell = dummy_cell();
    bind(&cell, c"w", c"B C");
    let cases: &[(&core::ffi::CStr, &[bool])] = &[
        // `$name`: the literal `x` and `,y` are gaps, the value is the span.
        (c"x$w,y", &[false, true, true, true, false, false]),
        // `${name}` produces the same span shape.
        (c"x${w},y", &[false, true, true, true, false, false]),
        // `$(( … ))` output splits like any expansion.
        (c"x$((1+1)),y", &[false, true, false, false]),
        // `$( … )` output is splittable; the literals around it are not.
        (
            c"x$(printf \"B C\"),y",
            &[false, true, true, true, false, false],
        ),
        // A fully quoted expansion keeps every byte protected by the mask;
        // the provenance still marks the span (the mask is what blocks). The
        // harness text keeps the literal quote bytes (gaps here, unmarked).
        (
            c"x\"$w\",y",
            &[false, false, true, true, true, false, false, false],
        ),
    ];
    for (word, want) in cases {
        let (res, mask, origin) = expand_origin(&cell, &ShortCStr::from(*word), &[]);
        let bytes = res.as_bytes().unwrap();
        assert_eq!(bytes.len(), mask.len(), "{word:?}: mask parallel to text");
        assert!(!origin.splittable(bytes.len()), "{word:?}: origin closed");
        assert_eq!(&splittable_all(&origin, bytes.len()), want, "{word:?}");
    }
}

#[test]
fn percent_arm_records_its_fd_number() {
    let cell = dummy_cell();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    cache.insert(ShortCStr::from(c"v"), exported_fd(1000));
    let (res, _mask, origin) = substitute_arg_marked(
        &ShortCStr::from(c"x%v,y"),
        &[Unquoted; 5],
        &[],
        Join::Args,
        PercentArm::Fires,
        TildeArm::Fires,
        EscapeArm::Folds,
        &mut cache,
        &cell,
    )
    .unwrap();
    assert_eq!(res.as_bytes().unwrap(), b"x1000,y");
    assert_eq!(
        splittable_all(&origin, res.len()),
        vec![false, true, true, true, true, false, false]
    );
}

#[test]
fn percent_arm_records_only_a_substitution_in_a_mixed_word() {
    // Task #252, per-arm granularity: in one word the bound `%v` records its
    // fd number while the unbound `%nosuchfd` fallback records nothing — the
    // digits split, the literal fallback's bytes never do (the splitter cuts
    // only what an expansion produced, LESSONS: "Field splitting is an
    // expansion-only rule").
    let cell = ForkCell::new(ShellState::new());
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    let fd = dev_null.as_raw();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"v"), fdvar(dev_null));
    let (res, mask, origin) =
        expand_origin(&cell, &ShortCStr::from(c"x%v%nosuchfd"), &[Unquoted; 12]);
    let bytes = res.as_bytes().unwrap();
    let number = format!("{}", fd);
    assert_eq!(bytes.len(), mask.len(), "mask parallel to text");
    assert_eq!(bytes, format!("x{number}%nosuchfd").as_bytes());
    let mut want = vec![false];
    want.extend(core::iter::repeat_n(true, number.len()));
    want.extend(core::iter::repeat_n(false, c"%nosuchfd".count_bytes()));
    assert_eq!(splittable_all(&origin, bytes.len()), want);
}

#[test]
fn dollar_at_arm_unquoted_joins_with_the_ifs_byte() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"a b", c"c"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    // `x$@y` unquoted: bash joins the positionals with the first IFS byte
    // and the splitter cuts that byte (`IFS=:; set -- a b; printf %s x$@`
    // → `[xa][b]`), so the arm records one span and no boundaries.
    let (res, mask, origin) = expand_origin(&cell, &ShortCStr::from(c"x$@y"), &[]);
    assert_eq!(res.as_bytes().unwrap(), b"xa b cy");
    assert_eq!(mask.len(), res.len());
    assert_eq!(
        splittable_all(&origin, res.len()),
        vec![false, true, true, true, true, true, false]
    );
    assert!(
        origin.boundaries_at(4).is_empty(),
        "the separator is the boundary"
    );
    assert!(!origin.ends_quoted(res.len()));
}

#[test]
fn dollar_at_arm_quoted_records_a_span_and_a_boundary_per_positional() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"a b", c"c"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    // `x"$@"y`: no separator (bash emits none in a quote region), spans on
    // both positionals, a quoted boundary at the second's start. The harness
    // keeps the quote bytes in the expanded text; the mask marks the quoted
    // region, so the trigger byte's bit selects the quoted arm.
    let (res, mask, origin) = expand_origin(
        &cell,
        &ShortCStr::from(c"x\"$@\"y"),
        &[Unquoted, Quoted, Quoted, Quoted, Quoted, Unquoted],
    );
    assert_eq!(res.as_bytes().unwrap(), b"x\"a bc\"y");
    assert_eq!(mask.len(), res.len());
    assert_eq!(
        splittable_all(&origin, res.len()),
        vec![false, false, true, true, true, true, false, false]
    );
    assert!(
        origin.boundaries_at(1).is_empty(),
        "the first positional has no boundary"
    );
    assert_eq!(
        origin.boundaries_at(5),
        [(5, true)],
        "boundary at the second's start"
    );
    assert!(!origin.ends_quoted(res.len()));
}

#[test]
fn dollar_star_arm_records_one_span_and_no_boundary() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_positional(
        [c"a", c"b"]
            .into_iter()
            .map(ShortCStr::from)
            .map(ImportedStr::shell)
            .collect(),
    );
    let (res, _mask, origin) = expand_origin(&cell, &ShortCStr::from(c"x$*y"), &[]);
    assert_eq!(res.as_bytes().unwrap(), b"xa by");
    assert_eq!(
        splittable_all(&origin, res.len()),
        vec![false, true, true, true, false]
    );
    assert!(
        origin.boundaries_at(2).is_empty(),
        "$* is one joined string"
    );
}

/// A cell with a fixed `IFS` and positional list, for the `Join::Text` pins.
fn text_cell(ifs: ShortCStr, positionals: &[&'static core::ffi::CStr]) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.ifs = ifs;
        state.set_positional(
            positionals
                .iter()
                .map(|c| ImportedStr::shell(ShortCStr::from(*c)))
                .collect(),
        );
    }
    cell
}

/// The `Join::Text` arm as the wrapper runs it (task #288): the text, its mask
/// and the provenance the arm records for its own output bytes.
fn expand_text(
    cell: &ForkCell<ShellState>,
    word: &ShortCStr,
    mask: &[MaskBit],
) -> (ShortCStr, Vec<MaskBit>, Origin) {
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    substitute_arg_marked(
        word,
        mask,
        &[],
        Join::Text,
        PercentArm::Fires,
        TildeArm::Fires,
        EscapeArm::Folds,
        &mut cache,
        cell,
    )
    .unwrap()
}

#[test]
fn text_arm_dollar_at_space_joins_whatever_the_ifs_and_quote_bit() {
    // bash 5.3.20 (task #288): `IFS=:; v="$@"` → `[a b c]`, `IFS=; v="$@"`
    // → `[a b c]`, and unquoted `IFS=:; v=x$@` → `[xa b]` — the space, not
    // the `IFS` byte, and no reading of the quote bit.
    let cell = text_cell(c":".into(), &[c"a b", c"c"]);
    let quoted = expand_text(&cell, &ShortCStr::from(c"$@"), &[Quoted, Quoted]);
    assert_eq!(quoted.0.as_bytes().unwrap(), b"a b c");
    let unquoted = expand_text(&cell, &ShortCStr::from(c"x$@y"), &[]);
    assert_eq!(unquoted.0.as_bytes().unwrap(), b"xa b cy");
    let empty_ifs = text_cell(ShortCStr::new(), &[c"a b", c"c"]);
    let glued = expand_text(&empty_ifs, &ShortCStr::from(c"$@"), &[Quoted, Quoted]);
    assert_eq!(glued.0.as_bytes().unwrap(), b"a b c");
}

#[test]
fn text_arm_dollar_star_joins_on_the_first_ifs_byte_and_concatenates_when_empty() {
    // bash 5.3.20: `IFS=:; v="$*"` → `[a:b]`, `IFS=; v="$*"` → `[ab]`.
    let cell = text_cell(c":".into(), &[c"a", c"b"]);
    let colon = expand_text(&cell, &ShortCStr::from(c"$*"), &[Quoted, Quoted]);
    assert_eq!(colon.0.as_bytes().unwrap(), b"a:b");
    let empty = text_cell(ShortCStr::new(), &[c"a", c"b"]);
    let glued = expand_text(&empty, &ShortCStr::from(c"$*"), &[Quoted, Quoted]);
    assert_eq!(glued.0.as_bytes().unwrap(), b"ab");
}

#[test]
fn text_arm_keeps_an_empty_trailing_positional_and_is_empty_without_any() {
    // bash 5.3.20: `set -- a ""; v="$@"` → `[a ]` — the trailing join space
    // is text; with no positionals the text is empty.
    let cell = text_cell(c" ".into(), &[c"a", c""]);
    let (res, _mask, _origin) = expand_text(&cell, &ShortCStr::from(c"$@"), &[Quoted, Quoted]);
    assert_eq!(res.as_bytes().unwrap(), b"a ");
    let none = text_cell(c" ".into(), &[]);
    let (res, _mask, _origin) = expand_text(&none, &ShortCStr::from(c"$@"), &[Quoted, Quoted]);
    assert_eq!(res.as_bytes().unwrap(), b"");
}

#[test]
fn text_arm_braced_spellings_reach_the_same_arm_as_the_unbraced_ones() {
    // bash 5.3.20 (task #743): `IFS=:; v="${@}"` → `[a b]`, `IFS=:; v="${*}"`
    // → `[a:b]`, `IFS=; v="${*}"` → `[ab]`. The braced spellings route here
    // through `substitute/brace.rs` → `at_star::braced_arm`, so each equals the
    // unbraced one byte for byte — one arm, no drift.
    let cell = text_cell(c":".into(), &[c"a", c"b"]);
    let braced_at = expand_text(&cell, &ShortCStr::from(c"${@}"), &[Quoted; 4]);
    assert_eq!(braced_at.0.as_bytes().unwrap(), b"a b");
    let bare_at = expand_text(&cell, &ShortCStr::from(c"$@"), &[Quoted; 2]);
    assert_eq!(
        braced_at.0.as_bytes().unwrap(),
        bare_at.0.as_bytes().unwrap()
    );
    let braced_star = expand_text(&cell, &ShortCStr::from(c"${*}"), &[Quoted; 4]);
    assert_eq!(braced_star.0.as_bytes().unwrap(), b"a:b");
    let bare_star = expand_text(&cell, &ShortCStr::from(c"$*"), &[Quoted; 2]);
    assert_eq!(
        braced_star.0.as_bytes().unwrap(),
        bare_star.0.as_bytes().unwrap()
    );
    // The empty `IFS` concatenates for `$*` and space-joins for `$@`, braced
    // exactly as bare.
    let empty = text_cell(ShortCStr::new(), &[c"a", c"b"]);
    let glued = expand_text(&empty, &ShortCStr::from(c"${*}"), &[Quoted; 4]);
    assert_eq!(glued.0.as_bytes().unwrap(), b"ab");
    let spaced = expand_text(&empty, &ShortCStr::from(c"${@}"), &[Quoted; 4]);
    assert_eq!(spaced.0.as_bytes().unwrap(), b"a b");
    // The braced spelling records the same spans and **no** boundary: no
    // splitter consumes the text (task #744 — `let` left this surface).
    let (res, _mask, origin) = expand_text(&cell, &ShortCStr::from(c"x = ${@}"), &[Quoted; 7]);
    assert_eq!(res.as_bytes().unwrap(), b"x = a b");
    assert_eq!(
        splittable_all(&origin, res.len()),
        vec![false, false, false, false, true, false, true]
    );
    assert!(
        origin.boundaries_at(6).is_empty(),
        "a text surface cuts nothing"
    );
}

#[test]
fn text_arm_records_a_span_per_positional_and_no_boundary() {
    // `x$@y` over `3 4`: text `x3 4y`, one span per positional and **no**
    // boundary — the join space is text and no splitter consumes it (task
    // #744: `let` runs the splitting pipeline, whose `Join::Args` boundaries are
    // its word list).
    let cell = text_cell(c" ".into(), &[c"3", c"4"]);
    let (res, _mask, origin) = expand_text(&cell, &ShortCStr::from(c"x$@y"), &[]);
    assert_eq!(res.as_bytes().unwrap(), b"x3 4y");
    assert_eq!(
        splittable_all(&origin, res.len()),
        vec![false, true, false, true, false]
    );
    assert!(
        origin.boundaries_at(3).is_empty(),
        "the text arm cuts nothing"
    );
    assert!(!origin.ends_quoted(res.len()));
}

/// An `ExportedFd` with a fixed raw number, so a `%name` pin asserts exact
/// bytes. `export_to` is `dup2`, whose kernel contract is to return `raw`; the
/// source's `LocalFd` closing afterwards leaves the duplicate open.
fn exported_fd(raw: i32) -> ExportedFd {
    let (src, _dst) = sys::pipe::pipe2(0).unwrap();
    src.export_to(raw).unwrap()
}

/// `word_fields` is exactly the **pre-glob** half of `substitute_args`:
/// pathname-expanding its fields with the argument policy reproduces
/// `substitute_args`' word list. The redirect target calls `word_fields` and
/// globs at the target's own base (the pinned `%CWD` under strict) with the
/// no-match policy the argument pipeline shares (task #369), so the half they
/// share must stay one pipeline (task #278).
#[test]
fn word_fields_are_the_pre_glob_step_of_substitute_args() {
    let cell = dummy_cell();
    for word in [
        c"plain",
        c"$var",
        c"$multi_word",
        c"$empty",
        c"x$var",
        c"${var}",
        c"nomatch*",
        c"$@",
        c"$*",
    ] {
        let w = ShortCStr::from(word);
        let mut cache = HashMap::new();
        let fields =
            word_fields(&w, &[], &[], false, PercentArm::Fires, &mut cache, &cell).unwrap();
        let mut want: Vec<ShortCStr> = Vec::new();
        for (field, mask) in &fields {
            // `substitute_args::push_word`: a fully quoted field is kept
            // whole, any other field is pathname-expanded.
            if super::surface::fully_quoted(mask) {
                want.push(field.clone());
                continue;
            }
            for expanded in crate::glob::expand(field, mask, &cell).unwrap() {
                want.push(expanded);
            }
        }
        let got =
            super::substitute_args(core::slice::from_ref(&w), &[], &[], &[false], &cell).unwrap();
        assert_eq!(got, want, "word {word:?}");
    }
}

// --- task #371: the `%` arm's per-surface policy, at the helper level ---

/// The redirect target enters the shared field pipeline with the `%` arm
/// **off** (task #371, bash 5.3.9 measured: `echo hi > a%log$(echo x)` opens
/// the literal `a%logx`). A bound name reaches the field as its own text; the
/// other trigger — the `$var` arm — still expands (`var` → `value`, the seeded
/// `dummy_cell`). The argument policy, the other half of the same data,
/// substitutes the bound name (the twin row).
#[test]
fn the_off_policy_leaves_a_bound_percent_literal() {
    let cell = dummy_cell();
    let dev_null = sys::openat2::open(c"/dev/null", 0).unwrap();
    cell.borrow_mut()
        .unwrap()
        .fds
        .insert(ShortCStr::from(c"log"), fdvar(dev_null));
    let w = ShortCStr::from(c"a%log$var");
    let mut cache = HashMap::new();
    let fields = word_fields(&w, &[], &[], false, PercentArm::Off, &mut cache, &cell).unwrap();
    let texts: Vec<Vec<u8>> = fields
        .iter()
        .map(|(f, _)| f.as_bytes().unwrap().to_vec())
        .collect();
    assert_eq!(texts, vec![b"a%logvalue".to_vec()], "the `%` arm is off");
    let mut cache = HashMap::new();
    let fields = word_fields(&w, &[], &[], false, PercentArm::Fires, &mut cache, &cell).unwrap();
    let texts: Vec<Vec<u8>> = fields
        .iter()
        .map(|(f, _)| f.as_bytes().unwrap().to_vec())
        .collect();
    assert_eq!(texts.len(), 1);
    let text = &texts[0];
    let middle = text[1..text.len() - 5].to_vec();
    assert!(
        text.starts_with(b"a")
            && text.ends_with(b"value")
            && !middle.is_empty()
            && middle.iter().all(|b| b.is_ascii_digit()),
        "the argument surface's arm fires, got {text:?}"
    );
}

// --- task #561: the word of a colon operator is a word, so it is expanded ---

/// The fields of one word, as text lists — the pipeline the argument pass runs,
/// so the word's own quote bits are visible to it.
fn colon_field_texts(
    cell: &ForkCell<ShellState>,
    word: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
    quoted: bool,
) -> Vec<Vec<u8>> {
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    word_fields(
        word,
        mask,
        spans,
        quoted,
        PercentArm::Fires,
        &mut cache,
        cell,
    )
    .unwrap()
    .iter()
    .map(|(f, _)| f.as_bytes().unwrap().to_vec())
    .collect()
}

/// The `:?` bail's message word: the arm bails, so the plain helper cannot
/// unwrap; every row here is what bash puts in `u: <word>`.
fn colon_question_word(
    cell: &ForkCell<ShellState>,
    word: &'static core::ffi::CStr,
    mask: &[MaskBit],
    spans: &[usize],
) -> Vec<u8> {
    let err = substitute_arg(
        &ShortCStr::from(word),
        mask,
        spans,
        &mut HashMap::new(),
        cell,
    )
    .unwrap_err();
    match err.current_context() {
        ResolveError::ParamNullOrNotSet { word, .. } => word.as_bytes().unwrap().to_vec(),
        other => panic!("expected the `:?` bail, got {other:?}"),
    }
}

/// `cell` with `HOME` set to `/h/o/m/e`, the `HOME` bash was measured with.
fn home_cell(cell: ForkCell<ShellState>) -> ForkCell<ShellState> {
    bind(&cell, c"HOME", c"/h/o/m/e");
    cell
}

#[test]
fn colon_dash_word_expands_command_substitution() {
    // bash 5.3.9 prints `hi` for both spellings (master printed the literal
    // `$(printf hi)`). The word's mask governs only the word's own expansion,
    // and the whole `${ … }` result keeps the outer reference's bit.
    let cell = dummy_cell();
    let word = ShortCStr::from(c"${u:-$(printf hi)}");
    let (res, mask, expanded) = expand_marked(&cell, &word, &[Unquoted; 18], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"hi");
    assert_eq!(
        mask,
        vec![Unquoted; 2],
        "the result keeps the outer trigger's bit"
    );
    assert!(expanded, "the word ran a command substitution");
    let (res, mask, _) = expand_marked(&cell, &word, &[Quoted; 18], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"hi");
    assert_eq!(
        mask,
        vec![Quoted; 2],
        "a quoted reference keeps the result quoted"
    );
    // The word's own mask is discarded on the way out, which is what bash does:
    // an unquoted region splits after a word that quoted its own space
    // (`${u:-'a b'}` → `a`, `b`), while a fully quoted reference is one word
    // (`"${u:-'a b'}"` → `a b`).
    let word = ShortCStr::from(c"${u:-a b}");
    let mask = [
        Unquoted, Unquoted, Unquoted, Unquoted, Unquoted, Quoted, Quoted, Quoted, Unquoted,
    ];
    assert_eq!(
        colon_field_texts(&cell, &word, &mask, &[], false),
        vec![b"a".to_vec(), b"b".to_vec()]
    );
    assert_eq!(
        colon_field_texts(&cell, &word, &[Quoted; 9], &[], true),
        vec![b"a b".to_vec()]
    );
}

#[test]
fn colon_dash_word_expands_parameter_and_arithmetic() {
    // bash: `${u:-$v}` → `V` and `${u:-$((1+2))}` → `3` (master printed both
    // spellings literally). An empty word is a word too: `${u:-}` gives the
    // empty word, so the reference expands to nothing.
    let cell = dummy_cell();
    bind(&cell, c"v", c"V");
    assert_eq!(expand(&cell, c"${u:-$v}", &[]), b"V");
    assert_eq!(expand(&cell, c"${u:-$((1+2))}", &[]), b"3");
    assert_eq!(expand(&cell, c"${u:-}", &[]), b"");
}

#[test]
fn colon_assign_stores_the_expanded_word() {
    // bash keeps the store and the printed word equal; a fresh `u` per row,
    // since `:=` only takes the word when the parameter is null.
    let cell = env_cell();
    assert_eq!(expand(&cell, c"${u:=$(printf hi)} [$u]", &[]), b"hi [hi]");
    assert_eq!(var_of(&cell.borrow().unwrap(), c"u"), b"hi");
    let cell = env_cell();
    bind(&cell, c"v", c"V");
    assert_eq!(expand(&cell, c"${u:=$v} [$u]", &[]), b"V [V]");
    assert_eq!(var_of(&cell.borrow().unwrap(), c"u"), b"V");
}

#[test]
fn colon_assign_tilde_uses_the_word_mask() {
    // The word's own quote bits decide its expansion (bash, `HOME=/h/o/m/e`):
    // mask-unquoted `${u:=~/x}` → `/h/o/m/e/x`, mask-quoted `"${u:=~/x}"` → `~/x`,
    // and a zero-byte span at the word's end keeps the tilde literal
    // (`"${u:=~""}"` → `~`) — only the span says the pair was there.
    assert_eq!(
        expand_marked(
            &home_cell(env_cell()),
            &ShortCStr::from(c"${u:=~/x}"),
            &[Unquoted; 9],
            &[]
        )
        .0
        .as_bytes()
        .unwrap(),
        b"/h/o/m/e/x"
    );
    assert_eq!(
        expand_marked(
            &home_cell(env_cell()),
            &ShortCStr::from(c"${u:=~/x}"),
            &[Quoted; 9],
            &[]
        )
        .0
        .as_bytes()
        .unwrap(),
        b"~/x"
    );
    assert_eq!(
        expand_marked(
            &home_cell(env_cell()),
            &ShortCStr::from(c"${u:=~}"),
            &[Unquoted; 7],
            &[6]
        )
        .0
        .as_bytes()
        .unwrap(),
        b"~"
    );
}

#[test]
fn colon_assign_folds_unquoted_backslash() {
    // bash: `${u:=a\ b}` → `a b` (POSIX #2.2.1 folds an unquoted pair) while
    // `"${u:=a\ b}"` keeps `a\ b` (#2.2.2 keeps a `\` before a non-special byte).
    let cell = env_cell();
    let word = ShortCStr::from(c"${u:=a\\ b}");
    let (res, _, _) = expand_marked(&cell, &word, &[Unquoted; 10], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a b");
    assert_eq!(var_of(&cell.borrow().unwrap(), c"u"), b"a b");
    let cell = env_cell();
    let (res, _, _) = expand_marked(&cell, &word, &[Quoted; 10], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a\\ b");
}

#[test]
fn colon_assign_keeps_single_quoted_dollar_literal() {
    // The tokenizer hands the word as `\$v` with its bytes masked (single quotes
    // contribute no bytes), and the quoted `\` arm keeps the dollar literal:
    // bash stores `$v` for `w=${u:='$v'}`, and so does fdshell.
    let cell = env_cell();
    let mask = [
        Unquoted, Unquoted, Unquoted, Unquoted, Unquoted, Quoted, Quoted, Quoted,
    ];
    let (res, _, _) = expand_marked(&cell, &ShortCStr::from(c"${u:=\\$v}"), &mask, &[]);
    assert_eq!(res.as_bytes().unwrap(), b"$v");
    assert_eq!(var_of(&cell.borrow().unwrap(), c"u"), b"$v");
}

#[test]
fn colon_plus_word_is_lazy() {
    // `$(exit 3)` is observable through `${?}` in the same word: bash runs the
    // word only for the branch that takes it, so an arm that keeps the value (or
    // takes nothing) leaves the status alone. A fresh cell per row: the status
    // and the assignment persist through the cell.
    for (word, want) in [
        (c"${v:+$(exit 3)}|${?}", b"|3".to_vec()),
        (c"${u:+$(exit 3)}|${?}", b"|0".to_vec()),
        (c"${u:-$(exit 3)}|${?}", b"|3".to_vec()),
        (c"${v:-$(exit 3)}|${?}", b"V|0".to_vec()),
        (c"${v:=$(exit 3)}|${?}", b"V|0".to_vec()),
    ] {
        let cell = env_cell();
        bind(&cell, c"v", c"V");
        assert_eq!(expand(&cell, word, &[]), want, "{word:?}");
    }
}

#[test]
fn colon_question_word_expands_unquoted() {
    // Every row measured in bash 5.3.9: the message word of `:?` goes through the
    // pipeline **unquoted** even inside a quoted reference (`~` and `a\ b` both
    // expand), and a zero-byte span makes an empty word present (`${u:?~""}` keeps
    // the tilde literal through the span).
    let cell = home_cell(env_cell());
    assert_eq!(
        colon_question_word(&cell, c"${u:?$(printf boom)}", &[], &[]),
        b"boom"
    );
    assert_eq!(
        colon_question_word(&cell, c"${u:?~}", &[], &[]),
        b"/h/o/m/e"
    );
    assert_eq!(colon_question_word(&cell, c"${u:?a\\ b}", &[], &[]), b"a b");
    assert_eq!(colon_question_word(&cell, c"${u:?~}", &[], &[6]), b"~");
    assert_eq!(colon_question_word(&cell, c"${u:?$v}", &[], &[]), b"");
}

#[test]
fn colon_question_message_respects_literal_emptiness() {
    // `${u:?}` has no word ⇒ the default message; `${u:?""}` has an empty word
    // **with** a span at its start (the tokenizer records the pair), so the
    // message is empty (bash); `${u:?$(true)}` has a word that *expands* to empty
    // — a different input shape, and bash reports an empty message too.
    let cell = env_cell();
    assert_eq!(
        colon_question_word(&cell, c"${u:?}", &[], &[]),
        b"parameter null or not set"
    );
    assert_eq!(colon_question_word(&cell, c"${u:?}", &[], &[5]), b"");
    assert_eq!(colon_question_word(&cell, c"${u:?$(true)}", &[], &[]), b"");
    // The **quoted** `"${u:?""}"` reads the same as the `[5]` span row above:
    // the body scan records the pair's stripped-body offset into the token's
    // spans (task #571), so this layer sees the present empty word either way.
}

#[test]
fn colon_word_positional_joins_match_bash() {
    // Two positionals (`arg1`, `arg2` — bash `set -- a b`). `:-` keeps the
    // argument join, so a quoted word keeps the positional boundaries and yields
    // two fields; `:=` joins into the one scalar it stores (`a b`, and `a,b` with
    // `IFS=,` and `$*`); the `:?` message space-joins whatever the `IFS` is.
    let cell = positional_cell_with_n(3);
    let word = ShortCStr::from(c"${u:-$@}");
    assert_eq!(
        colon_field_texts(&cell, &word, &[Quoted; 8], &[], true),
        vec![b"arg1".to_vec(), b"arg2".to_vec()]
    );
    assert_eq!(
        colon_field_texts(&cell, &word, &[], &[], false),
        vec![b"arg1".to_vec(), b"arg2".to_vec()]
    );
    assert_eq!(expand(&cell, c"${u:=$@}", &[]), b"arg1 arg2");
    let cell = positional_cell_with_n(3);
    assert_eq!(
        colon_question_word(&cell, c"${u:?x$@}", &[], &[5]),
        b"xarg1 arg2"
    );
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c",");
    assert_eq!(expand(&cell, c"${u:=$*}", &[]), b"arg1,arg2");
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c",");
    assert_eq!(
        colon_question_word(&cell, c"${u:?x$*}", &[], &[5]),
        b"xarg1 arg2"
    );
    // The braced spellings take the same scalar arms (task #853): the `:=`
    // join ignores a non-default `IFS` for `${@}` and joins `${*}` on its
    // first byte — concatenating on an empty one — and the `:?` message
    // space-joins both whatever the `IFS` is. Before the fix the braced
    // spellings fell through to the IFS join (`arg1,arg2` / `arg1 arg2`).
    let cell = positional_cell_with_n(3);
    assert_eq!(expand(&cell, c"${u:=${@}}", &[]), b"arg1 arg2");
    let cell = positional_cell_with_n(3);
    assert_eq!(expand(&cell, c"${u:=${*}}", &[]), b"arg1 arg2");
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c",");
    assert_eq!(expand(&cell, c"${u:=${@}}", &[]), b"arg1 arg2");
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c",");
    assert_eq!(expand(&cell, c"${u:=${*}}", &[]), b"arg1,arg2");
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c"");
    assert_eq!(expand(&cell, c"${u:=${*}}", &[]), b"arg1arg2");
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c"");
    assert_eq!(expand(&cell, c"${u:=${@}}", &[]), b"arg1 arg2");
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c",");
    assert_eq!(
        colon_question_word(&cell, c"${u:?${@}}", &[], &[]),
        b"arg1 arg2"
    );
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c",");
    assert_eq!(
        colon_question_word(&cell, c"${u:?${*}}", &[], &[]),
        b"arg1 arg2"
    );
    let cell = positional_cell_with_n(3);
    cell.borrow_mut().unwrap().ifs = ShortCStr::from(c"");
    assert_eq!(
        colon_question_word(&cell, c"${u:?${*}}", &[], &[]),
        b"arg1 arg2"
    );
}

#[test]
fn colon_word_truncated_paren_prints_verbatim() {
    // Task #174: the body scanner walks the `$( … )` / backtick span whole, so
    // a feed whose span never closes ends as an unclosed region and prints
    // verbatim before any arm (or the guard) runs. The guard itself is pinned
    // by `param_op::word::truncated::tests`; its word-level contract still
    // needs it for direct feeds like `u=; echo "${u:=a $(echo b}"`.
    let cell = env_cell();
    assert_eq!(expand(&cell, c"${u:=$(echo }", &[]), b"${u:=$(echo }");
    let cell = env_cell();
    assert_eq!(expand(&cell, c"${u:=`echo }", &[]), b"${u:=`echo }");
    // The guard skips `\X` pairs (the tokenizer writes a single-quoted `$` as
    // `\$`), so an escaped dollar in a cut word opens no span: the word expands
    // and the quoted-`\` arm keeps the dollar literal.
    let cell = env_cell();
    assert_eq!(expand(&cell, c"${u:=\\$(echo }", &[]), b"$(echo ");
    // A span that **closes** inside the word is no fragment, so the word runs:
    // `` `true` `` prints nothing (bash's `` "${u:=`echo hi`}" `` row, pinned in
    // `tests/unset_expand.rs`, is the same shape with an output).
    let cell = env_cell();
    assert_eq!(expand(&cell, c"${u:=`true`}", &[]), b"");
    // The closing backtick is sought past the escape pair, so the span closes and
    // the word runs — and `ab\c` is no command, so the row is not the literal.
    let cell = env_cell();
    let got = substitute_arg(
        &ShortCStr::from(c"${u:=`ab\\c`}"),
        &[],
        &[],
        &mut HashMap::new(),
        &cell,
    );
    let got = got.map(|(r, _)| r.as_bytes().unwrap().to_vec());
    assert!(
        !matches!(&got, Ok(text) if *text == *b"`ab\\c`"),
        "the span closes past the escape, so the word runs and is not the literal: {got:?}"
    );
}

#[test]
fn colon_word_nested_brace_is_expanded() {
    // Task #174: the nested `${ … }` opens a level, so its `}` closes the
    // nested op and the word expands — bash's `x` (re-measured).
    let cell = env_cell();
    assert_eq!(expand(&cell, c"${u:=${v:-x}}", &[]), b"x");
}

#[test]
fn colon_word_mask_shorter_than_word_is_unquoted() {
    // A mask that stops short of the word carries no information for the rest of
    // it, so those bytes pad unquoted — the rule every mask-independent caller
    // uses — and the escape folds as if the word were unquoted throughout.
    let cell = env_cell();
    let word = ShortCStr::from(c"${u:=a\\ b}");
    let (res, _, _) = expand_marked(&cell, &word, &[Quoted; 6], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a b");
    let cell = env_cell();
    let (res, _, _) = expand_marked(&cell, &word, &[], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a b");
    // With a bit for every byte the quoted arm answers instead (bash `a\ b`).
    let cell = env_cell();
    let (res, _, _) = expand_marked(&cell, &word, &[Quoted; 10], &[]);
    assert_eq!(res.as_bytes().unwrap(), b"a\\ b");
}

#[test]
fn colon_word_spans_are_rebased() {
    // The spans belonging to the word are the ones at or inside its own byte
    // range, and they are what the tilde gate reads: `~/x` with a pair at the
    // word's start, or `~` with a pair at its end, stay literal (bash). A span in
    // front of the operator belongs to the name or the operator and is dropped, so
    // the tilde expands.
    assert_eq!(
        expand_marked(
            &home_cell(env_cell()),
            &ShortCStr::from(c"${u:=~/x}"),
            &[Unquoted; 9],
            &[5]
        )
        .0
        .as_bytes()
        .unwrap(),
        b"~/x"
    );
    assert_eq!(
        expand_marked(
            &home_cell(env_cell()),
            &ShortCStr::from(c"${u:=~}"),
            &[Unquoted; 7],
            &[6]
        )
        .0
        .as_bytes()
        .unwrap(),
        b"~"
    );
    assert_eq!(
        expand_marked(
            &home_cell(env_cell()),
            &ShortCStr::from(c"${u:=~}"),
            &[Unquoted; 7],
            &[3]
        )
        .0
        .as_bytes()
        .unwrap(),
        b"/h/o/m/e"
    );
    // The rebasing is a subtraction, and the position is what the tilde gate
    // reads: a span **past** the tilde-prefix (the prefix ends at the first `/`,
    // inclusive) leaves the tilde expandable — bash prints `[<HOME>/x]` for
    // `~/x""`, so this word's relative index 2 is not a prefix byte.
    assert_eq!(
        expand_marked(
            &home_cell(env_cell()),
            &ShortCStr::from(c"${u:=~/x}"),
            &[Unquoted; 9],
            &[7]
        )
        .0
        .as_bytes()
        .unwrap(),
        b"/h/o/m/e/x"
    );
}

fn prompt_run(word: &'static core::ffi::CStr, cell: &ForkCell<ShellState>) -> Vec<u8> {
    substitute_prompt_run(&ShortCStr::from(word), &[], cell)
        .unwrap()
        .as_bytes()
        .unwrap()
        .to_vec()
}

/// The prompt surface's entry point, pinned at its own granularity (task #620).
/// Its only caller is `repl::prompt::render::expand`, whose rows pin the mask
/// grammar; what is pinned here is what *this* function decides — the policies it
/// names — on the empty mask every prompt caller passes. The `%` arm fires, the
/// tilde arm is off, and no splitting runs (D-620-4, D-620-5).
#[test]
fn the_prompt_entry_point_names_the_policies_it_is_called_with() {
    let cell = dummy_cell();
    assert_eq!(prompt_run(c"$hello", &cell), b"world");
    assert_eq!(prompt_run(c"$((1+1))", &cell), b"2");
    assert_eq!(prompt_run(c"a  $hello  b", &cell), b"a  world  b");
    assert_eq!(prompt_run(c"$var", &cell), b"value");
    assert_eq!(prompt_run(c"\"$var\"", &cell), b"\"value\"");
}

/// The single-word entry (`substitute_one`, task #830): a trigger word
/// borrows its mask and spans — the `""` span keeps an empty expansion as
/// one empty field, and an unquoted expansion IFS-splits, exactly as the
/// quartet path answers.
#[test]
fn substitute_one_borrows_mask_and_spans() {
    let cell = dummy_cell();
    let quoted_empty = super::substitute_one(
        &ShortCStr::from(c"$empty"),
        &[Unquoted; 6],
        &[0],
        true,
        &cell,
    )
    .unwrap();
    assert_eq!(quoted_empty.len(), 1);
    assert_eq!(quoted_empty[0].as_bytes().unwrap(), b"");
    let split = super::substitute_one(
        &ShortCStr::from(c"$multi_word"),
        &[Unquoted; 12],
        &[],
        false,
        &cell,
    )
    .unwrap();
    assert_eq!(split.len(), 2);
    assert_eq!(split[0].as_bytes().unwrap(), b"two");
    assert_eq!(split[1].as_bytes().unwrap(), b"words");
}
