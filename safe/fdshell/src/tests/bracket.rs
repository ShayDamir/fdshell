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
    borrow_state, capture_stderr, capture_stdout, make_cell, reports, run_cond_list, run_one,
    run_script,
};
use crate::error::cmd::CmdError;
use crate::state::ShellState;
use alloc::vec;
use alloc::vec::Vec;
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

/// The bytes a script writes to standard output.
fn script_out(bytes: &[u8]) -> Vec<u8> {
    capture_stdout(|| {
        let cell = make_cell();
        run_script(bytes, &cell).unwrap();
    })
}

/// The `BASH_REMATCH` store a script leaves behind, as bytes: what
/// `${BASH_REMATCH[i]}`, `${BASH_REMATCH[@]}` and `${#BASH_REMATCH[@]}` all
/// read. The runner is the script one so a row may set the pattern's variable
/// first (`v='a)b'; [[ "a)b" =~ $v ]]`).
fn rematch(bytes: &[u8]) -> Vec<Vec<u8>> {
    let cell = make_cell();
    run_script(bytes, &cell).unwrap();
    let state = borrow_state(&cell);
    state
        .elements_of(&c"BASH_REMATCH".into())
        .into_iter()
        .map(|value| value.as_bytes().unwrap().to_vec())
        .collect()
}

/// The expected `BASH_REMATCH` elements, from the bytes each one holds.
fn words(elements: &[&[u8]]) -> Vec<Vec<u8>> {
    elements.iter().map(|e| e.to_vec()).collect()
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

/// `=~` matches an extended regular expression (task #756) and fills
/// `BASH_REMATCH`: leftmost-longest, the loop groups keeping the last
/// iteration's span, a group that did not participate answering the empty
/// string. Every row measured on bash 5.3.20 on this host.
#[test]
fn regex_leftmost_longest_rows() {
    assert_eq!(rc(b"[[ ab =~ a ]]"), 0);
    assert_eq!(rc(b"[[ ab =~ z ]]"), 1);
    assert_eq!(rematch(b"[[ ab =~ (a|ab) ]]"), words(&[b"ab", b"ab"]));
    assert_eq!(rematch(b"[[ ab =~ a|ab ]]"), words(&[b"ab"]));
    assert_eq!(rematch(b"[[ abc =~ a* ]]"), words(&[b"a"]));
    assert_eq!(rematch(b"[[ b =~ a* ]]"), words(&[b""]));
    assert_eq!(rematch(b"[[ \"\" =~ ^$ ]]"), words(&[b""]));
    assert_eq!(rematch(b"[[ a =~ a{0} ]]"), words(&[b""]));
    assert_eq!(rematch(b"[[ abc =~ (ab|a) ]]"), words(&[b"ab", b"ab"]));
    assert_eq!(rc(b"[[ cabotage =~ cat ]]"), 1);
    assert_eq!(rematch(b"[[ abc =~ .* ]]"), words(&[b"abc"]));
    // A match that does not start at 0 carries its own start, and an empty
    // match at the very end is a match of its own.
    assert_eq!(rematch(b"[[ ab =~ b ]]"), words(&[b"b"]));
    assert_eq!(rematch(b"[[ ab =~ c*$ ]]"), words(&[b""]));
    // `a+*` is `(a+)*`: the second operator applies to the repetition in front
    // of it, so the whole word is matched.
    assert_eq!(rematch(b"[[ aa =~ a+* ]]"), words(&[b"aa"]));
}

/// The group spans: a loop group keeps one span — the last iteration's — and a
/// group that did not participate is the empty string.
#[test]
fn regex_group_spans() {
    assert_eq!(rematch(b"[[ aaa =~ (a)* ]]"), words(&[b"aaa", b"a"]));
    assert_eq!(rematch(b"[[ abab =~ (a|ab)+ ]]"), words(&[b"abab", b"ab"]));
    assert_eq!(rematch(b"[[ ab =~ (a|b)* ]]"), words(&[b"ab", b"b"]));
    assert_eq!(
        rematch(b"[[ abab =~ (a)(b)+ ]]"),
        words(&[b"ab", b"a", b"b"])
    );
    assert_eq!(rematch(b"[[ abc =~ (a)|(c) ]]"), words(&[b"a", b"a", b""]));
    assert_eq!(rematch(b"[[ b =~ (a|)b ]]"), words(&[b"b", b""]));
    assert_eq!(rematch(b"[[ aaa =~ (a|)* ]]"), words(&[b"aaa", b"a"]));
    assert_eq!(rematch(b"[[ aaa =~ (a*)* ]]"), words(&[b"aaa", b"aaa"]));
    assert_eq!(
        rematch(b"[[ xyz =~ (x)?(y)?z ]]"),
        words(&[b"xyz", b"x", b"y"])
    );
    assert_eq!(
        rematch(b"[[ abc =~ ((a)(b)) ]]"),
        words(&[b"ab", b"ab", b"a", b"b"])
    );
    // A two-arm alternation whose second arm is a sequence: the arm's own code
    // is never skipped, so the group keeps the iteration that ran it.
    assert_eq!(rematch(b"[[ cab =~ (a|b) ]]"), words(&[b"a", b"a"]));
    assert_eq!(rematch(b"[[ cab =~ (a|ab) ]]"), words(&[b"ab", b"ab"]));
}

/// `.`, the anchors and the escapes: `.` takes the newline, `^` anchors
/// anywhere, `$` only at the end, and an unquoted `\X` is the literal `X` —
/// there are no backreferences, as the host libc has none either.
#[test]
fn regex_anchor_and_escape_rows() {
    assert_eq!(script_rc(b"printf -v s 'a\\nb'; [[ $s =~ a.b ]]"), 0);
    assert_eq!(script_rc(b"printf -v s 'ab\\n'; [[ $s =~ ab$ ]]"), 1);
    assert_eq!(rc(b"[[ xab =~ ^ab ]]"), 1);
    assert_eq!(script_rc(b"printf -v s 'ab\\n'; [[ $s =~ ^ab ]]"), 0);
    assert_eq!(rc(b"[[ a^b =~ a^b ]]"), 1);
    assert_eq!(rc(b"[[ \"a)b\" =~ a\\)b ]]"), 0);
    assert_eq!(rc(b"[[ \"a<b\" =~ a\\<b ]]"), 0);
    assert_eq!(rc(b"[[ abba =~ (a)(b)\\2\\1 ]]"), 1);
    assert_eq!(rc(b"[[ a =~ \\w ]]"), 1);
    assert_eq!(rc(b"[[ a.b =~ a\\.b ]]"), 0);
    assert_eq!(rc(b"[[ axb =~ a\\.b ]]"), 1);
}

/// The intervals, with the host libc's quirks: `{,m}` means `{0,m}`.
#[test]
fn regex_interval_rows() {
    assert_eq!(rematch(b"[[ aaaa =~ a{2,3} ]]"), words(&[b"aaa"]));
    assert_eq!(rematch(b"[[ ab =~ a{,2} ]]"), words(&[b"a"]));
    assert_eq!(rematch(b"[[ ab =~ a{,} ]]"), words(&[b"a"]));
    assert_eq!(rematch(b"[[ aaa =~ a{1,1} ]]"), words(&[b"a"]));
    assert_eq!(rc(b"[[ ab =~ a{2,} ]]"), 1);
    assert_eq!(rc(b"[[ aa =~ a{2,} ]]"), 0);
}

/// The malformed patterns the host libc rejects. bash answers rc 2; fdshell's
/// `[[ ]]` parse errors live in the rc-1 family, which
/// `POSIX_COMPATIBILITY.md` records — so the report converts at the arm (task
/// #771) and the printed leaf is what still names the ERE.
#[test]
fn regex_malformed_patterns_report() {
    for pat in [
        &b"a[b"[..],
        &b"(a"[..],
        &b"[z-a]"[..],
        &b"[a-c-x]"[..],
        &b"[[:bogus:]]"[..],
        &b"[[:alpha:]-z]"[..],
        &b"a{2,1}"[..],
        &b"a{x}"[..],
        &b"a{2,3"[..],
        &b"{1,2}"[..],
        &b"*"[..],
        &b"+"[..],
        &b"?"[..],
        &b"[]"[..],
        &b"[^]"[..],
        &b"a[\\]b"[..],
    ] {
        let mut bytes = Vec::from(b"[[ a =~ ");
        bytes.extend_from_slice(pat);
        bytes.extend_from_slice(b" ]]");
        regex_reports(&bytes);
    }
}

/// One malformed ERE: status 1 and the printed leaf naming the pattern.
fn regex_reports(bytes: &[u8]) {
    let err = capture_stderr(|| {
        let cell = make_cell();
        run_one(bytes, &cell).unwrap();
        assert_eq!(exit_code(&cell), 1);
    });
    reports(&err, b"malformed ERE pattern");
}

/// The bracket expression: `^` negates and `!` does not (measured — ERE and
/// glob disagree here), a leading `]` is a member, a backslash is a literal
/// member, and `[:class:]` is the glob matcher's own table.
#[test]
fn regex_class_rows() {
    assert_eq!(rc(b"[[ a1b =~ a[a-z1]b ]]"), 0);
    assert_eq!(rc(b"[[ a1b =~ a[^x]b ]]"), 0);
    assert_eq!(rc(b"[[ a1b =~ a[!x]b ]]"), 1);
    assert_eq!(rc(b"[[ axb =~ a[!x]b ]]"), 0);
    assert_eq!(rc(b"[[ a]b =~ a[]]b ]]"), 0);
    assert_eq!(rc(b"[[ a\\b =~ a[b] ]]"), 0);
    assert_eq!(rc(b"[[ a1b =~ a[[:digit:]]b ]]"), 0);
    assert_eq!(rc(b"[[ ab =~ a[[:digit:]]b ]]"), 1);
    assert_eq!(rc(b"[[ - =~ [-] ]]"), 0);
    assert_eq!(rc(b"[[ - =~ [a-] ]]"), 0);
}

/// `BASH_REMATCH`'s lifecycle: unset at startup, `[whole, g1 … gn]` on a match,
/// **cleared** on no match, and readable through all three reader forms.
#[test]
fn regex_rematch_lifecycle() {
    let cell = make_cell();
    run_one(b"[[ ab =~ a ]]", &cell).unwrap();
    let state = borrow_state(&cell);
    assert_eq!(
        state.elements_of(&c"BASH_REMATCH".into()),
        vec![c"a".into()]
    );
    assert!(state.holds_str_array(&c"BASH_REMATCH".into()));
    let cell = make_cell();
    run_one(b"[[ ab =~ (a) ]]", &cell).unwrap();
    let state = borrow_state(&cell);
    assert_eq!(
        state.elements_of(&c"BASH_REMATCH".into()),
        vec![c"a".into(), c"a".into()]
    );
    let cell = make_cell();
    // Two statements: `run_script` splits on `;` first, as the statement
    // layer does — `run_one` is the per-statement boundary (task #823).
    run_script(b"[[ ab =~ (a) ]]; [[ b =~ z ]]", &cell).unwrap();
    let state = borrow_state(&cell);
    assert!(state.elements_of(&c"BASH_REMATCH".into()).is_empty());
}

/// `local BASH_REMATCH` shadows and restores like every other name: the
/// function's match fills its own local scope, and the outer array is back once
/// the function returns — the pre-existing frame store the plan said to ride, no
/// new scope code (bash-identical on the shadow/restore rows, measured).
#[test]
fn regex_rematch_local_shadows_and_restores() {
    assert_eq!(
        script_out(b"[[ xy =~ (x) ]]; f() { local BASH_REMATCH; [[ ab =~ (a) ]]; echo \"in=${BASH_REMATCH[0]}\"; }; f; echo \"out=${BASH_REMATCH[0]}\""),
        b"in=a\nout=x\n"
    );
}

/// The unset-at-startup row: no seed, so `holds_str_array` is false until the
/// first match creates the name (bash: `declare -p BASH_REMATCH` → not found).
#[test]
fn regex_rematch_is_unset_at_startup() {
    let cell = make_cell();
    run_one(b"true", &cell).unwrap();
    let state = borrow_state(&cell);
    assert!(!state.holds_str_array(&c"BASH_REMATCH".into()));
}

/// A `readonly BASH_REMATCH` refuses the write and prints the violation line,
/// while the match itself still succeeds — bash's shape, measured (rc 0, the
/// array untouched).
#[test]
fn regex_rematch_readonly_write_is_refused() {
    let err = capture_stderr(|| {
        let cell = make_cell();
        run_script(b"readonly BASH_REMATCH; [[ ab =~ (a) ]]", &cell).unwrap();
        let state = borrow_state(&cell);
        assert_eq!(exit_code(&cell), 0);
        assert!(state.elements_of(&c"BASH_REMATCH".into()).is_empty());
    });
    reports(&err, b"readonly variable");
}

/// The three reader forms answer through the store: `${BASH_REMATCH[i]}`,
/// `${BASH_REMATCH[@]}` and `${#BASH_REMATCH[@]}` need no reader code.
#[test]
fn regex_rematch_reads_through_the_store() {
    assert_eq!(
        script_out(b"[[ abc =~ (a)(b) ]]; echo \"${BASH_REMATCH[0]}|${BASH_REMATCH[1]}|${BASH_REMATCH[2]}|${#BASH_REMATCH[@]}\""),
        b"ab|a|b|3\n"
    );
    assert_eq!(
        script_out(b"[[ abc =~ (a)(b) ]]; echo ${BASH_REMATCH[@]}"),
        b"ab a b\n"
    );
}

/// The RHS word's boundaries: a matched `( … )` pair swallows the statement's
/// separators whole, `|` is a word byte, and a `)`, `&`, `<`, `>` at pair depth
/// 0 hands the grammar a token it refuses.
#[test]
fn regex_rhs_word_boundaries() {
    assert_eq!(rematch(b"[[ \"a b\" =~ (a b) ]]"), words(&[b"a b", b"a b"]));
    assert_eq!(rematch(b"[[ \"a;b\" =~ (a;b) ]]"), words(&[b"a;b", b"a;b"]));
    assert_eq!(
        rematch(b"[[ \"a&&b\" =~ (a&&b) ]]"),
        words(&[b"a&&b", b"a&&b"])
    );
    assert_eq!(rematch(b"[[ ab =~ (a|b) ]]"), words(&[b"a", b"a"]));
    assert_eq!(rematch(b"[[ ab =~ ((a)) ]]"), words(&[b"a", b"a", b"a"]));
    assert_eq!(rematch(b"[[ ab =~ a|b ]]"), words(&[b"a"]));
    // A double pipe reaches the engine as one word too: `a||b` is `a | (empty) |
    // b`, the empty alternative the host's glibc accepts, and on `b` the longest
    // arm at the leftmost start wins.
    assert_eq!(rc(b"[[ b =~ a||b ]]"), 0);
    assert_eq!(rematch(b"[[ b =~ a||b ]]"), words(&[b"b"]));
    assert_eq!(rematch(b"[[ ab =~ (a)b ]]"), words(&[b"ab", b"a"]));
    for bytes in [
        &b"[[ ab =~ a)b ]]"[..],
        &b"[[ ab =~ a&b ]]"[..],
        &b"[[ ab =~ a;b ]]"[..],
        &b"[[ ab =~ a<b ]]"[..],
        &b"[[ ab =~ a>b ]]"[..],
        &b"[[ ab =~ a b ]]"[..],
    ] {
        assert!(usage_converts(bytes), "expected {bytes:?} to be malformed");
    }
}

/// A quoted RHS is the literal pattern and an unquoted `$var` is an ERE — the
/// mask carries the quoting through the `case` pattern surface.
#[test]
fn regex_quoted_rhs_is_literal() {
    assert_eq!(script_rc(b"p=\"a|b\"; [[ ab =~ \"$p\" ]]"), 1);
    assert_eq!(script_rc(b"p=$'a|b'; [[ ab =~ $p ]]"), 0);
    assert_eq!(script_rc(b"p=\"(a|b)\"; [[ ab =~ $p ]]"), 0);
    assert_eq!(rc(b"[[ ab =~ \"a|b\" ]]"), 1);
    assert_eq!(rc(b"[[ ab =~ \"a\\.b\" ]]"), 1);
    assert_eq!(rc(b"[[ x =~ \"\" ]]"), 0);
    assert_eq!(rematch(b"[[ x =~ \"\" ]]"), words(&[b""]));
    // A `${ … }` region owns its bytes inside the right-hand side too, so the
    // word's separators survive the expansion (the `region.rs` rule).
    assert_eq!(script_rc(b"v='a b'; [[ \"a b\" =~ ${v} ]]"), 0);
    assert_eq!(script_rc(b"v='a;b'; [[ \"a;b\" =~ ${v} ]]"), 0);
    assert_eq!(script_rc(b"v='a|b'; [[ \"a|b\" =~ ${v} ]]"), 0);
    // A word byte written *inside* the region is the region's own: `${v%)}` is
    // one word whose `)` is data, so the expansion reaches the engine whole
    // (measured on bash 5.3.20: both shells match `a)b`).
    assert_eq!(
        rematch(b"v='a)b'; [[ \"a)b\" =~ ${v%)} ]]"),
        words(&[b"a)b"])
    );
    // A free `)` arrives only from an expansion — the word rules end the word at
    // a source-level one — and the engine reads it as the literal byte the host
    // libc does (measured on bash 5.3.20).
    assert_eq!(script_rc(b"v='a)b'; [[ \"a)b\" =~ $v ]]"), 0);
    assert_eq!(rematch(b"v='a)b'; [[ \"a)b\" =~ $v ]]"), words(&[b"a)b"]));
    assert_eq!(script_rc(b"v='a)b'; [[ \"ab\" =~ $v ]]"), 1);
    // Task #777: a `${ … }` inside a `[[ … ]]` body is consumed whole by the
    // byte scanner, so an inner `\|` or `(` never reaches the statement
    // splitter through the shared depth counter. Both rows are rc 1 silent
    // on bash 5.3.20, as before the fix — these pins guard the interaction.
    assert_eq!(script_rc(br#"v=x; [[ "a\|b" == ${v%\|} ]]"#), 1);
    assert_eq!(script_rc(br#"v=x; [[ "a(b" == ${v#(} ]]"#), 1);
}

/// A `[[ … ]]` body is not brace-expanded (bash brace-expands nothing inside a
/// conditional command), so the `==` side's `{n,m}` and the `=~` side's
/// interval both survive to their matcher.
#[test]
fn regex_brace_expansion_stays_out_of_the_body() {
    assert_eq!(rc(b"[[ a{2,3} == a{2,3} ]]"), 0);
    assert_eq!(rc(b"[[ ab == a{2,3} ]]"), 1);
    assert_eq!(rematch(b"[[ aaaa =~ a{2,3} ]]"), words(&[b"aaa"]));
    assert_eq!(script_out(b"echo [[ {a,b} ]]"), b"[[ a b ]]\n");
    assert_eq!(script_out(b"echo {a,b}"), b"a b\n");
}

/// A quoted operator word is an operand, never an operator: bash answers a
/// syntax error, fdshell the malformed expression. The gate matters now `=~`
/// matches — a live match at `[[ x "=~" a ]]` would be a new divergence.
#[test]
fn regex_operator_spellings_are_operands() {
    for bytes in [
        &b"[[ a \"=\" a ]]"[..],
        &b"[[ a \"==\" b ]]"[..],
        &b"[[ a \"!=\" b ]]"[..],
        &b"[[ a \"=~\" b ]]"[..],
        &b"[[ x =~a ]]"[..],
        &b"[[ x = ~ a ]]"[..],
        &b"[[ x \"\\=~\" a ]]"[..],
        &b"[[ a =~ ]]"[..],
        &b"[[ =~ a ]]"[..],
    ] {
        assert!(usage_converts(bytes), "expected {bytes:?} to be malformed");
    }
}

/// The connectives stay outside the RHS: `&&`/`||` **with spaces** are the
/// `[[ ]]` connectives, and the statement still runs after the match.
#[test]
fn regex_connectives_stay_outside_the_rhs() {
    assert_eq!(list_rc(b"[[ ab =~ a && b ]]"), 0);
    assert_eq!(list_rc(b"[[ ab =~ z || a ]]"), 0);
    assert_eq!(list_rc(b"[[ ab =~ (a|ab) && true ]]"), 0);
    assert_eq!(list_rc(b"[[ ab =~ a ]] && echo hit"), 0);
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

/// An empty operand is bash's empty-expression `0` (task #785): the
/// intcmp path shares `arith::eval_body`'s empty-token rule.
#[test]
fn an_empty_operand_is_zero() {
    assert_eq!(rc(b"[[ \"\" -eq 0 ]]"), 0);
    assert_eq!(rc(b"[[ 0 -eq \"\" ]]"), 0);
    assert_eq!(rc(b"[[ \"\" -ne 0 ]]"), 1);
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
