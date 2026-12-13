//! End-to-end rows for the `[[ … ]]` conditional command (task #457): the
//! measured table of the plan's §2, driven through the statement layer. Every
//! row was measured against bash 5.3.20 first; the rc-1 divergences (a
//! malformed expression, `=~`) are the accepted parse-error family and are
//! recorded in `POSIX_COMPATIBILITY.md`.

#![allow(clippy::unwrap_used)]

use super::run::{borrow_state, make_cell, run_cond_list, run_one, run_script};
use crate::error::cmd::CmdError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

/// The exit status one statement leaves behind.
fn rc(bytes: &[u8]) -> i32 {
    let cell = make_cell();
    run_one(bytes, &cell).unwrap();
    exit_code(&cell)
}

/// The exit status a cond list leaves behind: the `&&`/`||` rows, whose
/// operator is outside the brackets.
fn list_rc(bytes: &[u8]) -> i32 {
    let cell = make_cell();
    run_cond_list(bytes, &cell).unwrap();
    exit_code(&cell)
}

/// The exit status a whole script leaves behind, for the rows that need a
/// variable (`v="a b"; [[ $v == a* ]]`).
fn script_rc(bytes: &[u8]) -> i32 {
    let cell = make_cell();
    run_script(bytes, &cell).unwrap();
    exit_code(&cell)
}

fn exit_code(cell: &ForkCell<ShellState>) -> i32 {
    match &borrow_state(cell).last_status {
        WaitStatus::Exited(code) => *code,
        other => panic!("unexpected status {other:?}"),
    }
}

fn err_with(bytes: &[u8], want: fn(&CmdError) -> bool) -> bool {
    let cell = make_cell();
    matches!(
        run_one(bytes, &cell).unwrap_err().current_context(),
        e if want(e)
    )
}

/// A malformed `[[ … ]]` expression: fdshell's usage report, which is the
/// plan's rc-1 branch (bash says 2 and aborts too).
fn usage(bytes: &[u8]) -> bool {
    err_with(bytes, |e| matches!(e, CmdError::BracketUsage))
}

/// The pattern operators and the shared matcher's bracket grammar.
#[test]
fn pattern_matching_rows() {
    assert_eq!(rc(b"[[ ab == a[^c] ]]"), 0);
    assert_eq!(rc(b"[[ ab == a[!c] ]]"), 0);
    assert_eq!(rc(b"[[ .b == [^x]b ]]"), 0);
    // A quoted pattern byte is literal, so `["^"c]` is the class `^c`.
    assert_eq!(rc(b"[[ ab == a[\"^\"c] ]]"), 1);
    assert_eq!(rc(b"[[ xy = x* ]]"), 0);
    assert_eq!(rc(b"[[ a = a* ]]"), 0);
    // No case folding, no numeric coercion: the pattern is matched as bytes.
    assert_eq!(rc(b"[[ a == A ]]"), 1);
    assert_eq!(rc(b"[[ 1 == 01 ]]"), 1);
    assert_eq!(rc(b"[[ a != b ]]"), 0);
    assert_eq!(rc(b"[[ a == a ]]"), 0);
}

/// No word splitting and no pathname expansion on either side.
#[test]
fn no_split_no_glob_rows() {
    assert_eq!(script_rc(b"v=\"a b\"; [[ $v == a* ]]"), 0);
    assert_eq!(rc(b"[[ f == * ]]"), 0);
    assert_eq!(rc(b"[[ * == f ]]"), 1);
    assert_eq!(script_rc(b"v=a\\ b; [[ $v == a\\ * ]]"), 0);
}

/// The connectives stay inside the brackets, and group and negate.
#[test]
fn connective_rows() {
    assert_eq!(list_rc(b"[[ a == a && b == b ]] && echo both"), 0);
    assert_eq!(list_rc(b"[[ a == b || c == c ]] && echo or"), 0);
    assert_eq!(list_rc(b"[[ a == b && c == c ]] && echo no"), 1);
    assert_eq!(rc(b"[[ ( a == a ) ]]"), 0);
    assert_eq!(rc(b"[[ ! a == b ]]"), 0);
    assert_eq!(rc(b"[[ ! ! a ]]"), 0);
    // The outer `&&` still splits the statement, so the rows above run.
    assert_eq!(rc(b"[[ a == a ]]"), 0);
}

/// The `test` primaries, through the shared registry.
#[test]
fn primary_rows() {
    assert_eq!(rc(b"[[ -n a ]]"), 0);
    assert_eq!(rc(b"[[ -z a ]]"), 1);
    assert_eq!(rc(b"[[ a ]]"), 0);
    assert_eq!(rc(b"[[ \"\" ]]"), 1);
    assert_eq!(rc(b"[[ ! -f /nonexistent-fdshell ]]"), 0);
    assert_eq!(rc(b"[[ 1 -lt 2 ]]"), 0);
    assert_eq!(rc(b"[[ a < b ]]"), 0);
    assert_eq!(rc(b"[[ a > b ]]"), 1);
}

/// The malformed expression is a usage report, and `-a`/`-o` are not
/// connectives here.
#[test]
fn malformed_rows() {
    assert!(usage(b"[[ ]]"));
    assert!(usage(b"[[ a == ]]"));
    assert!(usage(b"[[ a b ]]"));
    assert!(usage(b"[[ -a a ]]"));
    // `-a`/`-o` after the closer: the statement is not a conditional command.
    assert!(err_with(b"[[ a == b ]] -a x", |e| matches!(
        e,
        CmdError::Parse
    )));
    assert!(err_with(b"[[ a == b ]] -o x", |e| matches!(
        e,
        CmdError::Parse
    )));
}

/// `=~` has no engine in the workspace (task #756 owns it).
#[test]
fn regex_is_unsupported() {
    let cell = make_cell();
    assert!(matches!(
        run_one(b"[[ a =~ b ]]", &cell)
            .unwrap_err()
            .current_context(),
        CmdError::BracketRegex
    ));
}

/// A command substitution in the body expands like anywhere else — the region
/// rides the shared depth counter — and a positional on the pattern side takes
/// the `case` rule (the first expanded word), which is where bash's `[[ ]]`
/// differs: there `"$@"` is the **whole** list, so `[[ "a b" == "$@" ]]` holds
/// in bash and not here (the plan's Q5: pin the shared surface, do not invent a
/// second rule).
#[test]
fn substitution_and_positional_rows() {
    assert_eq!(rc(b"[[ $(echo x) == x ]]"), 0);
    assert_eq!(script_rc(b"set -- a b; [[ a == \"$@\" ]]"), 0);
    assert_eq!(script_rc(b"set -- a b; [[ \"a b\" == \"$@\" ]]"), 1);
}
