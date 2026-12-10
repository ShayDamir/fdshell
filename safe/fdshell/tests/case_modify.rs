#![allow(clippy::unwrap_used)]

//! Program-level pins for the case-modification operators (`^` `^^` `,` `,,`
//! `~` `~~`, task #703). Every pinned value is a bash 5.3.20 output measured on
//! this machine, except the rows marked as measured divergences. The scalar
//! spellings are the bug: before the fix all six expanded empty; now they flip
//! the value's bytes' ASCII case.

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

/// Assign each expression to a variable, then print them with `printf "[%s]"`.
/// The assignment word is unquoted, so a pattern argument stays unquoted and its
/// metacharacter bytes stay live — the outer reference's quotes would make them
/// literal, the byte-level quote rule the pattern family shares
/// (`tests/pattern.rs`). `printf` keeps the empty results visible (`echo` drops
/// an empty unquoted word, as bash does).
fn cases(defs: &str, exprs: &[&str]) -> String {
    let mut script = String::from(defs);
    let mut prints = Vec::new();
    for (i, e) in exprs.iter().enumerate() {
        script.push_str(&format!("; r{i}={e}"));
        prints.push(format!("\"$r{i}\""));
    }
    let (out, err, code) = run(&format!("{script}; printf \"[%s]\" {}", prints.join(" ")));
    assert_eq!(code, 0, "stderr={err}");
    out
}

/// The six scalar spellings flip the value's bytes' ASCII case (bash 5.3.20,
/// `x=abcDEF`): `^`/`^^` upper, `,`/`,,` lower, `~`/`~~` toggle. The single
/// spelling acts on one byte, the doubled one on every byte. Before the fix all
/// six expanded empty — the whole braced content became the parameter name.
#[test]
fn the_six_scalar_spellings_flip_case() {
    assert_eq!(
        cases(
            "x=abcDEF",
            &["${x^}", "${x^^}", "${x,}", "${x,,}", "${x~}", "${x~~}"]
        ),
        "[AbcDEF][ABCDEF][abcDEF][abcdef][AbcDEF][ABCdef]"
    );
}

/// Toggle on a mixed-case value: `~` swaps the first byte's case, `~~` swaps
/// every byte's, and `,`/`,,` lower one / every byte (bash 5.3.20, `x=aBcD`).
#[test]
fn toggle_and_lower_flip_per_the_spelling() {
    assert_eq!(
        cases("x=aBcD", &["${x~}", "${x~~}", "${x,}", "${x,,}"]),
        "[ABcD][AbCd][aBcD][abcd]"
    );
}

/// An unset name without `set -u` expands to nothing at rc 0 — the agreement
/// row: bash and fdshell both answer empty.
#[test]
fn unset_name_expands_empty_without_nounset() {
    let (out, _err, code) = run(r#"unset y; printf "[%s]" "${y^^}" "#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]");
}

/// Under `set -u` the case arm bails like the pattern family and the plain
/// braced variable (rc 1), and the fix repairs the name: the message names `y`,
/// not the whole body `y^^` (before the fix it named `y^^`).
#[test]
fn case_arm_bails_under_nounset_naming_the_parameter() {
    let (_out, err, code) = run(r#"set -u; echo "[${y^^}]" "#);
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("y: unbound variable"), "stderr={err}");
    assert!(!err.contains("y^^"), "stderr={err}");
}

/// Positionals reach the case arm by name through the shared lookup (free via
/// `param_value`), exactly as `${1-def}` already answers: `set -- Ab Cd`.
#[test]
fn positionals_reach_the_case_arm_by_name() {
    assert_eq!(
        cases(
            "set -- Ab Cd",
            &["${1^}", "${1^^}", "${2,}", "${2,,}", "${1~}"]
        ),
        "[Ab][AB][cd][cd][ab]"
    );
}

/// The bash 5.2 pattern argument: a present pattern matches each candidate byte
/// and only the matching bytes are converted. An omitted pattern is `?`, which
/// matches every byte, so the patternless spelling is the same code path. All
/// rows on `x=abcDEF`, measured against bash 5.3.20.
#[test]
fn the_pattern_argument_converts_only_matching_bytes() {
    assert_eq!(
        cases(
            "x=abcDEF",
            &[
                "${x^a}",
                "${x^d}",
                "${x^?}",
                "${x^^?}",
                "${x~~D}",
                "${x^*}",
                "${x~~[A-F]}"
            ]
        ),
        "[AbcDEF][abcDEF][AbcDEF][ABCDEF][abcdEF][AbcDEF][abcdef]"
    );
}

/// A name with an operator on it goes through the parameter lookup, and that
/// lookup does not consult the array store (README:1572-1574) — the same shape
/// as the pinned `${a[1]-z}` -> `z`. So the array rows answer empty here, where
/// bash has the element. Pinned as a measured divergence.
#[test]
fn array_operator_rows_are_measured_divergences() {
    assert_eq!(
        cases("a=(Ab Cd)", &["${a[0]^}", "${a[@]^}", "${a[*]^}"]),
        "[][][]"
    );
}

/// `@`/`*` reach the case arm as one joined scalar: the doubled spellings flip
/// every byte of the joined value and match bash, while the single spellings
/// flip only the joined value's first byte where bash flips each element's
/// first byte (`set -- ab cd`). Pinned as measured.
#[test]
fn at_and_star_join_then_flip() {
    assert_eq!(
        cases("set -- ab cd", &["${@^}", "${@^^}", "${*^}", "${*^^}"]),
        "[Ab cd][AB CD][Ab cd][AB CD]"
    );
}

/// An operator byte at index 0 opens nothing (the name-in-front rule the
/// word-carrying arms share), so `${^x}` reads as the name `^x` — unset, empty
/// at rc 0 — where bash rejects it (`bad substitution`, rc 1). Pinned as a
/// measured divergence, consistent with the `${#name}` and `${:1}` families.
#[test]
fn an_index_zero_operator_reads_the_content_as_a_name() {
    let (out, _err, code) = run(r#"echo "[${^x}]" "#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]\n");
}

/// The flip is byte-level, ASCII only: `é` is two bytes and neither is an ASCII
/// letter, so `^^` leaves it unchanged, where bash flips the character to `É`
/// (README:1668, the substring arm's accepted precedent). Pinned as measured.
#[test]
fn the_flip_is_byte_level_not_character_level() {
    assert_eq!(cases("x=aBé", &["${x^}", "${x^^}"]), "[ABé][ABé]");
}
