#![allow(clippy::unwrap_used)]

//! The braced substring family (POSIX XCU 2.6.2, task #175). One row per line;
//! every bash value is the bash 5.3.20 output measured on this machine
//! (2026-12-08). Divergence rows pin fdshell's measured answer with the bash
//! value in the comment (the `tests/arrays.rs::pinned_as_measured` convention).

use std::process::{Command, Stdio};
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

fn run_bytes(script: &str) -> (Vec<u8>, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .unwrap();
    (output.stdout, output.status.code().unwrap_or(-1))
}

/// Every expression is assigned to a quoted word (the surface where an
/// expression may carry spaces), then all variables are printed with
/// `printf "[%s]"`, which keeps the empty results visible. `v=abcabc`, `a=1`,
/// `b` and `w` unset; every expectation is bash 5.3.20 unless the row says
/// otherwise.
fn subs(defs: &str, exprs: &[&str]) -> String {
    let mut script = String::from(defs);
    let mut prints = Vec::new();
    for (i, e) in exprs.iter().enumerate() {
        script.push_str(&format!("; r{i}=\"{e}\""));
        prints.push(format!("\"$r{i}\""));
    }
    let (out, err, code) = run(&format!("{script}; printf \"[%s]\" {}", prints.join(" ")));
    assert_eq!(code, 0, "stderr={err}");
    out
}

// --- offset, length, clamping, and the empty-result edges ---

#[test]
fn offset_and_length_match_bash() {
    let defs = "v=abcabc";
    //                 ${v:1}  ${v:1:2} ${v:0:6} ${v:3:100} ${v:10} ${v:6}
    //                 ${v:100:2} ${v:1:} ${v::} ${v::2}
    assert_eq!(
        subs(
            defs,
            &[
                "${v:1}",
                "${v:1:2}",
                "${v:0:6}",
                "${v:3:100}",
                "${v:10}",
                "${v:6}",
                "${v:100:2}",
                "${v:1:}",
                "${v::}",
                "${v::2}",
            ]
        ),
        "[bcabc][bc][abcabc][abc][][][][][][ab]"
    );
}

#[test]
fn negative_offsets_and_lengths_match_bash() {
    // `${v: -1}` and `${v: -2:-1}` are quoted-word spellings; unquoted, the
    // region is one word since task #707 (the space is word content — pinned by
    // `unquoted_space_inside_the_braces_is_one_word`). `${v::-2}` reaches parity
    // through the double colon: the first `:` is the marker, the next `:` is the
    // offset/length separator — empty offset, length `-2`.
    let defs = "v=abcabc";
    //                 ${v: -1} ${v::-2} ${v:0:-2} ${v:1:-1} ${v: -2:-1}
    //                 ${v:0:-6} ${v: -10:2} ${v:5:2}
    assert_eq!(
        subs(
            defs,
            &[
                "${v: -1}",
                "${v::-2}",
                "${v:0:-2}",
                "${v:1:-1}",
                "${v: -2:-1}",
                "${v:0:-6}",
                "${v: -10:2}",
                "${v:5:2}",
            ]
        ),
        "[c][abca][abca][bcab][b][][][c]"
    );
}

#[test]
fn a_negative_length_past_the_start_bails() {
    // bash 5.3.20: `substring expression < 0`, rc 1 — fdshell keeps rc 1 with
    // its own wording. Assert the message text, never a source frame.
    for expr in ["${v:0:-7}", "${v:5:-2}", "${v: -3:-4}"] {
        let (out, err, code) = run(&format!("v=abcabc; printf \"[%s]\" \"{expr}\""));
        assert_eq!(code, 1, "expr={expr} out={out} err={err}");
        assert_eq!(out, "", "expr={expr}");
        assert!(
            err.contains("substring expression < 0"),
            "expr={expr} err={err}"
        );
    }
}

// --- arithmetic operands (bash's model: $(), $(( )), ${} and references) ---

#[test]
fn arithmetic_operands_match_bash() {
    let defs = "v=abcabc; a=1";
    //                 1+1   2*1:2  1-1    a+b   ${v:a} ${v:$a} ${v:1:$a}
    //                 $((1))  $(echo 1)  ${v:v} (non-integer value -> 0)
    assert_eq!(
        subs(
            defs,
            &[
                "${v:1+1}",
                "${v:2*1:2}",
                "${v:1-1}",
                "${v:a+b}",
                "${v:a}",
                "${v:$a}",
                "${v:1:$a}",
                "${v:$((1))}",
                "${v:$(echo 1)}",
                "${v:v}",
            ]
        ),
        "[cabc][ca][abcabc][bcabc][bcabc][bcabc][b][bcabc][bcabc][abcabc]"
    );
}

#[test]
fn bare_paren_operand_is_a_syntax_error() {
    // bash 5.3.20: `${v:( )}` is an arithmetic syntax error, rc 1. A bare
    // `( )` is not the `$((…))` scan's empty wrapper, so it stays an error.
    let (out, err, code) = run("v=abc; printf \"[%s]\" \"${v:( )}\"");
    assert_eq!(code, 1, "out={out} err={err}");
    assert_eq!(out, "");
    assert!(err.contains("syntax error"), "err={err}");
}

// --- names, unset names, nounset ---

#[test]
fn names_the_shared_lookup_reads() {
    // bash 5.3.20: `[a][a]` — the positional and the `!a` indirect reference.
    // The shared lookup resolves both names for the arm, and since task #260 the
    // indirect **target** resolves through the parameter layer too, so `${!a:1}`
    // slices positional 1 as well: the row is bash parity now.
    let defs = "v=abcabc; a=1; set -- aa bb cc";
    assert_eq!(subs(defs, &["${1:1}", "${!a:1}"]), "[a][a]");
    // bash `[2][3]` — the array arm of task #532: `[@]` slices the **element
    // list**, so this is bash parity now (`tests/arrays.rs` owns the rows).
    let (out, err, code) = run("a1=(1 2 3); printf \"[%s]\\n\" \"${a1[@]:1}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[2]\n[3]\n");
}

#[test]
fn unset_names_with_and_without_nounset() {
    // bash 5.3.20: empty at rc 0 with `set -u` off.
    assert_eq!(subs("v=abcabc", &["${undef:1}"]), "[]");
    // bash 5.3.20 bails naming `undef` (bash's `-c` rc 127 quirk is accepted
    // repo-wide); fdshell bails at rc 1 with the same message text.
    let (out, err, code) = run("set -u; v=abcabc; printf \"[%s]\" \"${undef:1}\"");
    assert_eq!(code, 1, "out={out} err={err}");
    assert!(err.contains("undef: unbound variable"), "err={err}");
    // The operand's name bails first — bash agrees, naming `b`.
    let (out, err, code) = run("set -u; v=abcabc; printf \"[%s]\" \"${v:$b}\"");
    assert_eq!(code, 1, "out={out} err={err}");
    assert!(err.contains("b: unbound variable"), "err={err}");
}

#[test]
fn body_substitutions_run_before_the_name_lookup() {
    // bash 5.3.20 prints SIDE (the operand's substitution runs), then bails on
    // `undef` under `set -u` (rc 1; bash's `-c` quirk measures 127). fdshell
    // runs the operand first too — SIDE prints — and its operand text splices
    // to the empty string, which arith answers `0` on (task #785), so the
    // nounset name bail follows, as in bash.
    // The **order** is what this pins (LESSONS: "Never hold a ForkCell borrow
    // across a recursive call that re-borrows"); the wording is fdshell's.
    let (out, err, code) = run("set -u; v=abcabc; printf \"[%s]\" \"${undef:$(echo >&2 SIDE)}\"");
    assert_eq!(code, 1, "out={out} err={err}");
    assert_eq!(out, "");
    assert!(err.contains("SIDE"), "err={err}");
    assert!(err.contains("undef: unbound variable"), "err={err}");
}

// --- kept divergences (bash values in the comments) ---

#[test]
fn quote_bytes_are_stripped_before_the_arm_sees_them() {
    // bash 5.3.20: `v: '1': arithmetic syntax error`, rc 1 — a quote byte is
    // arithmetic syntax there. Here the tokenizer has already removed the
    // single-quote bytes, so the operand text is `1` and the row slices.
    assert_eq!(subs("v=abcabc", &["${v:'1'}"]), "[bcabc]");
    // An escaped quote pair folds to a quote byte before the arm (no word
    // pipeline here), so fdshell's arith sees `"1"` — a syntax error, rc 1,
    // as bash's is (measured; the wording is fdshell's).
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" \"${v:\\\"1\\\"}\"");
    assert_eq!(code, 1, "out={out} err={err}");
    assert!(err.contains("syntax error"), "err={err}");
}

#[test]
fn arith_splices_dollar_forms_only() {
    // bash 5.3.20: `` ${v:`echo 1`} `` is `bcabc` — bash splices backticks
    // into arithmetic too. fdshell's arith expands `$()`, `$(( ))` and `${}`
    // only, so the backtick text reaches the lexer and bails (rc 1).
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" \"${v:`echo 1`}\"");
    assert_eq!(code, 1, "out={out} err={err}");
    assert!(err.contains("syntax error"), "err={err}");
}

#[test]
fn unquoted_space_inside_the_braces_is_one_word() {
    // Task #707: the tokenizer keeps an unquoted `${ … }` region whole, so the
    // space is word content and the row slices (bash `[bc]`, re-measured). The
    // split spelling left `${v:1` (an unclosed brace, kept literal) and `:2}`.
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" ${v:1 :2}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[bc]");
    // bash 5.3.20 bails here (`' '1` is arithmetic syntax; the plan table's
    // `abcabc` predates this machine's bash) — fdshell's tokenizer strips the
    // quote bytes, the operand text is `1`, and the row slices. The divergence
    // is the quote-byte/arith rule, not the tokenizer's.
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" ${v:' '1}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[bcabc]");
}

#[test]
fn markers_with_nothing_behind_them_stay_names() {
    // bash 5.3.20: `bad substitution`, rc 1, for both — a marker needs a body
    // and a name in front of it. Here `${v:}` reads the name `v:` and `${:1}`
    // keeps the index-0 reading (the scan moves on), and an unset name with
    // `set -u` off expands to nothing at rc 0.
    assert_eq!(subs("v=abcabc", &["${v:}"]), "[]");
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" \"${:1}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]");
}

#[test]
fn slicing_counts_bytes_not_characters() {
    // bash 5.3.20 in the UTF-8 locale: `[b][3]` — characters. fdshell slices
    // bytes: `é` is two bytes, so `${m:2}` is `\xa9b` and `${#m}` is 4.
    let (out, code) =
        run_bytes("m=$(printf 'a\\xc3\\xa9b'); printf \"[%s][%s]\" \"${m:2}\" \"${#m}\"");
    assert_eq!(code, 0);
    assert_eq!(out, b"[\xa9b][4]".to_vec());
}

#[test]
fn the_first_colon_of_the_body_owns_the_second() {
    // The offset/length split is at the **first** `:` of the body — which is
    // why `var="${var::-1}"` trims the last byte — and `${v:a:-b}` is offset
    // `a` with length `-b` (both shells' arithmetic answers agree here).
    // bash 5.3.20 pin, measured 2026-12-08.
    assert_eq!(subs("v=abcabc; a=1", &["${v:a:-b}", "${v::2}"]), "[][ab]");
}
