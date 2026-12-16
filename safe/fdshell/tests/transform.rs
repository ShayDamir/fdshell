#![allow(clippy::unwrap_used)]

//! Program-level pins for the `${name@operator}` transform family (task #718).
//! Every pinned value is a bash 5.3.20 output measured on this machine
//! (2026-12-16), except the rows marked as measured divergences. Before the
//! fix the whole family expanded empty — the `@` never opened an operator, so
//! the whole braced content became the parameter name.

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

/// The case aliases: `@U` upper every byte (`^^`), `@u` the first byte (`^`),
/// `@L` lower every byte (`,,`) — measured equal to the case arms, including on
/// non-letters (bash 5.3.20, `x=abcDEF` / `x=abC` / `x=1ab`).
#[test]
fn the_case_aliases_answer_the_case_arms() {
    assert_eq!(
        cases("x=abcDEF", &["${x@U}", "${x@u}", "${x@L}"]),
        "[ABCDEF][AbcDEF][abcdef]"
    );
    assert_eq!(cases("x=abC", &["${x@u}", "${x@U}"]), "[AbC][ABC]");
    assert_eq!(cases("x=1ab", &["${x@u}", "${x^}"]), "[1ab][1ab]");
}

/// `@Q`/`@K`/`@k` always quote the value (bash 5.3.20, `x=abcDEF`): `'abcDEF'`
/// — K/k are Q's aliases on scalars.
#[test]
fn the_quoting_always_quotes() {
    assert_eq!(
        cases("x=abcDEF", &["${x@Q}", "${x@K}", "${x@k}"]),
        "['abcDEF']['abcDEF']['abcDEF']"
    );
    assert_eq!(cases("x='a b'", &["${x@Q}"]), "['a b']");
    assert_eq!(cases("x=\"a'b\"", &["${x@Q}"]), "['a'\\''b']");
}

/// The `$'…'` form for control and high bytes, and the printable-UTF-8 rule
/// (bash 5.3.20): `$'\a'`, `$'\001'`, `$'\177'`, `$'\351'`, `$'\E'`; a valid
/// printable sequence stays literal (`'aBé'`), an invalid one goes to octal.
#[test]
fn the_quoting_escape_set_is_measured() {
    let (out, err, code) = run(r#"x=$'\a'; printf "[%s]" "${x@Q}"
        x=$'\x01'; printf "[%s]" "${x@Q}"
        x=$'\x7f'; printf "[%s]" "${x@Q}"
        x=$'\xe9'; printf "[%s]" "${x@Q}"
        x=$'\x1b'; printf "[%s]" "${x@Q}"
        x=aBé; printf "[%s]" "${x@Q}"
        x=$'é\001'; printf "[%s]" "${x@Q}"
        x=$'a\x01b'"'"'c'; printf "[%s]" "${x@Q}"
        echo"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(
        out,
        "[$'\\a'][$'\\001'][$'\\177'][$'\\351'][$'\\E']['aBé'][$'é\\001'][$'a\\001b\\'c']\n"
    );
}

/// `@E` expands the value's escapes (bash 5.3.20, measured): the named set,
/// hex and octal, `\c` + byte, unknown kept, NUL truncating the rest.
#[test]
fn the_escape_expansion_is_measured() {
    let (out, err, code) = run(r#"x='a\tb'; printf "[%s]" "${x@E}"
        x='\x41'; printf "[%s]" "${x@E}"
        x='\101'; printf "[%s]" "${x@E}"
        x='\q'; printf "[%s]" "${x@E}"
        x='\c'; printf "[%s]" "${x@E}"
        x='\c@'; printf "[%s]" "${x@E}"
        x='\\'; printf "[%s]" "${x@E}"
        x='\097'; printf "[%s]" "${x@E}"
        x='ab\0cd'; printf "[%s]" "${x@E}"
        x='\u0041'; printf "[%s]" "${x@E}"
        x='\U0001F600'; printf "[%s]" "${x@E}"
        x='\cA'; printf "[%s]" "${x@E}" | od -An -tx1 | tr -d ' \n'
        echo"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a\tb][A][A][\\q][\\c][][\\][][ab][A][😀]5b015d\n");
}

/// `@a`/`@A` answer the attribute flags and the assignment form (bash 5.3.20,
/// measured): plain scalar empty / `x='abc'`; exported `x` / `declare -x e='1'`;
/// array `a` / `declare -a a='x'`; exported array `ax` / `declare -ax a='x'`;
/// empty array `a` / `declare -a b`; empty scalar `x=''`; inherited environ `x`.
#[test]
fn the_attribute_rows_are_measured() {
    let (out, err, code) = run(r#"x=abc; printf "[%s][%s]" "${x@a}" "${x@A}"
        e=1; export e; printf "[%s][%s]" "${e@a}" "${e@A}"
        a=(x y); printf "[%s][%s]" "${a@a}" "${a@A}"
        b=(x y); export b; printf "[%s][%s]" "${b@a}" "${b@A}"
        c=(); printf "[%s][%s]" "${c@a}" "${c@A}"
        d=; printf "[%s]" "${d@A}"
        printf "[%s]" "${PATH@a}"
        echo"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(
        out,
        "[][x='abc'][x][declare -x e='1'][a][declare -a a='x'][ax][declare -ax b='x'][a][declare -a c][d=''][x]\n"
    );
}

/// Parameter names are bound and attribute-less (bash 5.3.20: `${0@a}` empty),
/// except the registered `RANDOM`, which carries `i` (bash `i` / `declare -i`).
#[test]
fn parameters_are_bound_and_attribute_less() {
    let (out, err, code) = run(r#"printf "[%s][%s]" "${0@a}" "${0@A}"
        printf "[%s]" "${#@a}"
        printf "[%s][%s]" "${RANDOM@a}" "${RANDOM@A}" | sed "s/[0-9]\+/N/"
        echo"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[][][i][declare -i RANDOM='N']\n");
}

/// An unset name expands empty at rc 0 without `set -u` (bash and fdshell
/// agree), and positionals reach the family by name through the shared lookup.
#[test]
fn unset_names_and_positionals() {
    let (out, _err, code) = run(r#"unset y; printf "[%s]" "${y@Q}" "#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]");
    assert_eq!(cases("set -- Ab Cd", &["${1@U}", "${2@u}"]), "[AB][Cd]");
}

/// Under `set -u` the family bails like the pattern family and names the
/// parameter, not the whole body (bash 5.3.20: `nope: unbound variable`, rc 1;
/// before the fix the name was `nope@Q`). An out-of-range positional bails too.
#[test]
fn nounset_bails_naming_the_parameter() {
    for expr in [
        "${nope@Q}",
        "${nope@U}",
        "${nope@E}",
        "${nope@a}",
        "${nope@A}",
    ] {
        let (_out, err, code) = run(&format!("set -u; printf \"[%s]\" \"{expr}\" "));
        assert_eq!(code, 1, "expr={expr} stderr={err}");
        assert!(
            err.contains("nope: unbound variable"),
            "expr={expr} stderr={err}"
        );
        assert!(!err.contains("nope@"), "expr={expr} stderr={err}");
    }
    let (_out, err, code) = run("set -u; printf \"[%s]\" \"${1@Q}\" ");
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("1: unbound variable"), "stderr={err}");
}

/// **Accepted divergence, kept as measured** (bash 5.3.20, 2026-12-16): the
/// spellings outside the table and the prompt transform. `${x@z}`, `${x@W}`,
/// `${x@}` and `${@Q}` are bash's `bad substitution` at rc 1, where fdshell
/// answers empty at rc 0 — the `@` keeps its name reading, the #706 convention.
/// `${x@P}` prompt-expands in bash (`\n`→NL, `\t`→time, `\d`→date, `\H`→host,
/// `\w`→cwd); fdshell answers empty at rc 0 — the `repl/prompt` seam (#617-#619).
/// Pinned here so the divergence is measured, not assumed.
#[test]
fn the_out_of_table_spellings_stay_name_bytes() {
    let (out, _err, code) = run(r#"x=abc; printf "[%s][%s][%s]" "${x@z}" "${x@W}" "${x@}" "#);
    assert_eq!(code, 0);
    assert_eq!(out, "[][][]");
    let (out, _err, code) = run(r#"printf "[%s]" "${@Q}" "#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]");
    let (out, _err, code) = run(r#"x=abc; printf "[%s]" "${x@P}" "#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]");
}

/// **Accepted divergence, kept as measured** (bash 5.3.20, 2026-12-16): a
/// trailing byte after the operator is the family's ignored word, where bash
/// rejects the whole spelling (`bad substitution`, rc 1): `${x@QQ}` answers
/// `'abc'`, `${x@Uq}` the pattern-gated `abc`, `${x@uq}` the same.
#[test]
fn the_trailing_byte_is_the_ignored_word() {
    let (out, _err, code) = run(r#"x=abc; printf "[%s][%s][%s]" "${x@QQ}" "${x@Uq}" "${x@uq}" "#);
    assert_eq!(code, 0);
    assert_eq!(out, "['abc'][abc][abc]");
}

/// **Accepted divergence, kept as measured** (bash 5.3.20, 2026-12-16): the
/// array subscript shapes. The name with a subscript is not a name the
/// parameter layer can answer, so every transform on `${a[idx]@T}` /
/// `${a[@]@T}` / `${a[*]@T}` is empty at rc 0, where bash transforms element 0
/// (`AB`), the joined list (`AB CD`) and enumerates (`0 "ab" 1 "cd"`, `a a`).
/// The pattern and case family's residual, the same shape.
#[test]
fn the_array_shapes_stay_empty() {
    let (out, _err, code) = run(r#"a=(ab cd)
        printf "[%s][%s][%s]" "${a[0]@U}" "${a[@]@U}" "${a[*]@U}"
        printf "[%s][%s][%s]" "${a[0]@Q}" "${a[@]@Q}" "${a[*]@Q}"
        printf "[%s][%s][%s]" "${a[0]@a}" "${a[@]@a}" "${a[0]@A}"
        echo"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[][][][][][][][][]\n");
}

/// **Accepted divergence, kept as measured** (bash 5.3.20, 2026-12-16):
/// `SECONDS` is an integer variable in bash (`@a` → `i`, `@A` →
/// `declare -i SECONDS='0'`); fdshell has no `SECONDS` variable, so both rows
/// answer empty at rc 0. The `i` flag of the registered `RANDOM` is parity
/// (its own row above); `readonly`/`declare -i` for plain names is #732's seam.
#[test]
fn seconds_stays_a_measured_divergence() {
    let (out, _err, code) = run(r#"printf "[%s][%s]" "${SECONDS@a}" "${SECONDS@A}" "#);
    assert_eq!(code, 0);
    assert_eq!(out, "[][]");
}
