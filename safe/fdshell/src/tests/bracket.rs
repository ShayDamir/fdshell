//! End-to-end rows for the `[[ … ]]` conditional command (task #457): the
//! measured table of the plan's §2, driven through the statement layer. Every
//! row was measured against bash 5.3.20 first; a malformed expression and
//! `=~` are runtime reports that convert at the arm (task #771) — the rc-1
//! divergence from bash's parse-time syntax error is recorded in
//! `POSIX_COMPATIBILITY.md`. The six integer comparisons join in task #757:
//! they evaluate their operands arithmetically, and the rows below pin both
//! that leniency and the strict `[`/`test` reading it must not relax
//! (`tests/test.rs::bracket_test_integer_comparison_stays_strict`).

#![allow(clippy::unwrap_used)]

use super::run::{
    borrow_state, capture_stderr, make_cell, reports, run_cond_list, run_one, run_script,
};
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

/// A malformed `[[ … ]]` expression: the usage report converts at the arm
/// (task #771) — status 1, the statement ran. bash's syntax error is a
/// parse-time abort (rc 2, no tail), the recorded divergence.
fn usage_converts(bytes: &[u8]) -> bool {
    let cell = make_cell();
    run_one(bytes, &cell).unwrap();
    exit_code(&cell) == 1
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

/// The malformed expression is a converted usage report, and `-a`/`-o` are not
/// connectives here.
#[test]
fn malformed_rows() {
    assert!(usage_converts(b"[[ ]]"));
    assert!(usage_converts(b"[[ a == ]]"));
    assert!(usage_converts(b"[[ a b ]]"));
    assert!(usage_converts(b"[[ -a a ]]"));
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

/// `=~` has no engine in the workspace (task #756 owns it): the report converts
/// at the arm (task #771), status 1.
#[test]
fn regex_is_unsupported() {
    let cell = make_cell();
    run_one(b"[[ a =~ b ]]", &cell).unwrap();
    assert_eq!(exit_code(&cell), 1);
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

/// The six integer comparisons evaluate **both operands arithmetically** (task
/// #757), bash's whole-arithmetic model rather than lenient decimal: bases,
/// expressions, a padded word, a variable name and an unset one all resolve
/// through the workspace's arithmetic evaluator, and a run no longer aborts on
/// `[[ x -eq y ]]`. Every row measured on bash 5.3.20 first.
#[test]
fn integer_comparisons_evaluate_arithmetically() {
    assert_eq!(rc(b"[[ 3 -eq 03 ]]"), 0);
    assert_eq!(rc(b"[[ 0x3 -eq 3 ]]"), 0);
    assert_eq!(rc(b"[[ \" 3 \" -eq 3 ]]"), 0);
    assert_eq!(rc(b"[[ x -eq y ]]"), 0);
    // The statement no longer ends the run: the segment after it still runs.
    assert_eq!(script_rc(b"[[ x -eq y ]] ; echo after"), 0);
    // Bases and expressions, not just a decimal literal.
    assert_eq!(rc(b"[[ 1+1 -eq 2 ]]"), 0);
    assert_eq!(rc(b"[[ 2#11 -eq 3 ]]"), 0);
    assert_eq!(rc(b"[[ 8#10 -eq 8 ]]"), 0);
    assert_eq!(rc(b"[[ 010 -eq 8 ]]"), 0);
    // A name resolves through its value; a word-valued name is 0.
    assert_eq!(script_rc(b"x=0x10; [[ x -eq 16 ]]"), 0);
    assert_eq!(script_rc(b"a=abc; [[ a -eq 0 ]]"), 0);
}

/// One row per comparison arm with **both** of its answers, so no arm of the
/// six-way match survives a mutation: the unequal-operand rows below, plus the
/// equal-operand boundary (`3 OP 3`) that the loose and strict arms share. The
/// boundary is what separates `>` from `>=` and `<` from `<=` — a strict/loose
/// swap answers the same on every unequal row. The gate measured exactly that
/// miss on `intcmp.rs`'s `-gt` arm before the boundary rows joined.
#[test]
fn every_integer_arm_is_pinned_both_ways() {
    // Unequal operands (2 and 3): `-eq` is false both ways round, `-ne` true.
    assert_eq!(rc(b"[[ 2 -eq 3 ]]"), 1);
    assert_eq!(rc(b"[[ 3 -eq 2 ]]"), 1);
    assert_eq!(rc(b"[[ 2 -ne 3 ]]"), 0);
    assert_eq!(rc(b"[[ 3 -ne 2 ]]"), 0);
    assert_eq!(rc(b"[[ 2 -lt 3 ]]"), 0);
    assert_eq!(rc(b"[[ 3 -lt 2 ]]"), 1);
    assert_eq!(rc(b"[[ 2 -le 3 ]]"), 0);
    assert_eq!(rc(b"[[ 3 -le 2 ]]"), 1);
    assert_eq!(rc(b"[[ 3 -gt 2 ]]"), 0);
    assert_eq!(rc(b"[[ 2 -gt 3 ]]"), 1);
    assert_eq!(rc(b"[[ 3 -ge 2 ]]"), 0);
    assert_eq!(rc(b"[[ 2 -ge 3 ]]"), 1);
    // Equal operands: the boundary where the six parts.
    assert_eq!(rc(b"[[ 3 -eq 3 ]]"), 0);
    assert_eq!(rc(b"[[ 3 -ne 3 ]]"), 1);
    assert_eq!(rc(b"[[ 3 -lt 3 ]]"), 1);
    assert_eq!(rc(b"[[ 3 -le 3 ]]"), 0);
    assert_eq!(rc(b"[[ 3 -gt 3 ]]"), 1);
    assert_eq!(rc(b"[[ 3 -ge 3 ]]"), 0);
}

/// The operands are evaluated, not merely read: `i++` compares the
/// **pre-increment** value and writes the new one back (bash 5.3.20 leaves `i`
/// at 1 after the first row). The third row is what pins the write-back — the
/// two rc rows alone cannot tell a side effect from a constant.
#[test]
fn an_integer_operand_carries_its_side_effect() {
    assert_eq!(script_rc(b"i=0; [[ i++ -eq 0 ]]"), 0);
    assert_eq!(script_rc(b"i=0; [[ i++ -eq 1 ]]"), 1);
    assert_eq!(script_rc(b"i=0; [[ i++ -eq 0 ]]; [[ i -eq 1 ]]"), 0);
}

/// An operand that fails arithmetic evaluation reports through the `Resolve`
/// frame's own leaf — `division or modulo by zero in arithmetic expression` —
/// and the converted report lands status 1 (task #771): the frame no longer
/// reaches the caller, so the printed leaf is what still names the precise
/// error. bash answers with a warning and a false conditional instead
/// (`POSIX_COMPATIBILITY.md` records the divergence). Both operand positions
/// are rows: the two `eval_body` calls are two mapping sites, and a left-side
/// failure is the one the coverage report shows as uncovered when only the
/// right side is pinned.
#[test]
fn an_arithmetic_failure_reports_with_its_own_frame() {
    for bytes in [b"[[ 1 -eq 0/0 ]]", b"[[ 0/0 -eq 1 ]]"] {
        let err = capture_stderr(|| {
            let cell = make_cell();
            run_one(bytes, &cell).unwrap();
            let state = borrow_state(&cell);
            assert!(matches!(state.last_status, WaitStatus::Exited(1)));
        });
        reports(&err, b"division or modulo by zero");
    }
}
