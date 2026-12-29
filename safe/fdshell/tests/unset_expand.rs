#![allow(clippy::unwrap_used)]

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

// --- POSIX 2.6.2: an unset parameter expands to the empty string ---

#[test]
fn unset_braced_in_quotes_is_empty() {
    let (out, err, code) = run(r#"echo "[$undefined]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");
}

#[test]
fn unset_bare_names_concatenate_to_empty() {
    let (out, err, code) = run("echo [$x$y]");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");
}

#[test]
fn two_unset_braced_names_are_empty() {
    // The word collapses to nothing, so `echo` prints the blank line.
    let (out, err, code) = run(r#"echo "${a}${b}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "\n");
}

#[test]
fn unset_inside_a_word_keeps_the_neighbours() {
    let (out, _err, code) = run(r#"echo "[${x}y]""#);
    assert_eq!(code, 0);
    assert_eq!(out, "[y]\n");
    let (out, _err, code) = run(r#"echo "[a${x}b${y}c]""#);
    assert_eq!(code, 0);
    assert_eq!(out, "[abc]\n");
}

#[test]
fn unset_adjacent_to_literal_text() {
    let (out, _err, code) = run("echo ${unset}x");
    assert_eq!(code, 0);
    assert_eq!(out, "x\n");
    let (out, _err, code) = run("echo x${unset}y");
    assert_eq!(code, 0);
    assert_eq!(out, "xy\n");
}

#[test]
fn unset_expanded_as_a_printf_argument() {
    let (out, _err, code) = run(r#"printf "[%s]\n" "$unset""#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]\n");
}

// --- POSIX 2.7.1: `${#name}` of an unset parameter is length 0 ---

#[test]
fn unset_length_is_zero() {
    let (out, err, code) = run(r#"echo "${#undefined}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "0\n");
    let (out, _err, code) = run(r#"echo "${#undefined}x""#);
    assert_eq!(code, 0);
    assert_eq!(out, "0x\n");
}

#[test]
fn empty_length_name_is_zero_under_nounset() {
    // `${#}` is the length of the empty name. Bash prints `0` at rc 0 with and
    // without `set -u`, so the empty name must not reach the nounset bail.
    let (out, err, code) = run(r#"printf "%s\n" "[${#}]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[0]\n");
    let (out, err, code) = run(r#"set -u; printf "%s\n" "[${#}]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[0]\n");
    let (out, err, code) = run(r#"set -u; echo "[${#}y]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[0y]\n");
}

// --- `${!name}`: indirect expansion ---

#[test]
fn indirect_with_unset_target_is_empty() {
    let (out, err, code) = run(r#"q=missing; echo "[${!q}]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");
}

#[test]
fn indirect_with_unset_name_errors() {
    // bash: `undefined: invalid indirect expansion`, rc 1.
    let (_out, err, code) = run(r#"echo "[${!undefined}]""#);
    assert_eq!(code, 1, "stderr={err}");
    assert!(
        err.contains("undefined: invalid indirect expansion"),
        "stderr={err}"
    );
}

#[test]
fn indirect_name_bound_to_empty_errors() {
    // bash reports `: invalid variable name` (same rc); the target validation
    // of task #260 makes fdshell report the same wording.
    let (_out, err, code) = run(r#"p=""; echo "[${!p}]""#);
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains(": invalid variable name"), "stderr={err}");
}

#[test]
fn indirect_target_bound_to_empty_is_empty() {
    // `empty` is a real name bound to the empty string: length 0, not invalid.
    let (out, err, code) = run(r#"empty=""; e=empty; echo "[${!e}]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");
}

// --- `set -u` covers every parameter arm ---

#[test]
fn nounset_braced_var_fails() {
    let (_out, err, code) = run(r#"set -u; echo "[${x}]""#);
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("x: unbound variable"), "stderr={err}");
}

#[test]
fn nounset_braced_length_fails() {
    let (_out, err, code) = run(r#"set -u; echo "[${#x}]""#);
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("x: unbound variable"), "stderr={err}");
}

#[test]
fn nounset_indirect_unbound_target_fails() {
    // bash's message carries the whole body: `!q: unbound variable`.
    let (_out, err, code) = run(r#"set -u; q=missing; echo "[${!q}]""#);
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("!q: unbound variable"), "stderr={err}");
}

#[test]
fn nounset_off_restores_empty_for_every_arm() {
    let (out, _err, code) = run(r#"set -u; set +u; echo "[${x}]""#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]\n");
    let (out, _err, code) = run(r#"set -u; set +u; echo "${#x}""#);
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
}

// --- the `${#…}` arm's names: invalid names bail, parameters answer (#706) ---

#[test]
fn an_invalid_length_name_bails_where_bash_rejects_it() {
    // The `#` arm reads the body up to `}` as one plain name — the operator
    // bytes are swallowed — so ` `, `x:-y` and `a b` reach the name guard as
    // words that are neither a parameter name nor an identifier. Task #706:
    // they bail `{name}: invalid variable name` at rc 1, bash's own rc (its
    // wording is `bad substitution` — README's divergence bullet). Task #173
    // froze this row as the `[0]` rc 0 answer; the pin is now the fix.
    for script in [
        r#"printf "%s\n" "[${# }]""#,
        r#"printf "%s\n" "[${#x:-y}]""#,
        r#"printf "%s\n" "[${#a b}]""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(
            err.contains("invalid variable name"),
            "{script:?} stderr={err}"
        );
    }
}

#[test]
fn an_invalid_length_name_bails_under_nounset() {
    // The same names under `set -u`: rc was 1 and stays 1, and the message
    // moves from `…: unbound variable` to `…: invalid variable name` — the
    // name guard outranks the nounset bail now (task #706), so every row names
    // its bytes, the space name included (that nameless message was the one
    // STYLE §4.7 exception). `${#}` — the truly empty name — is not part of
    // this family: `empty_length_name_is_zero_under_nounset` owns that row.
    for (script, want) in [
        (
            r#"set -u; printf "%s\n" "[${# }]""#,
            " : invalid variable name",
        ),
        (
            r#"set -u; printf "%s\n" "[${#x:-y}]""#,
            "x:-y: invalid variable name",
        ),
        (
            r#"set -u; printf "%s\n" "[${#a b}]""#,
            "a b: invalid variable name",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
}

#[test]
fn special_parameter_lengths_answer_the_parameter() {
    // Task #259: the length arm resolves a positional and the special
    // parameters through the shared index map, so bash parity is the pin now.
    // Bash 5.3.20 with `set -- a b` (measured 2026-12-11): `${#1}` `[1]`,
    // `${#2}` `[1]`, `${#01}` `[1]`, `${#*}` `[2]`, `${#@}` `[2]`, `${#}` `[2]`,
    // `${#?}` `[1]`, `${#-}` `[3]` (its own flag string), `${#0}` `[4]` (its own
    // `$0`). fdshell's `-c` shell has `$0` = `sh` and no default flags, so its
    // own bytes are `[2]` and `[0]` — the shell's values, not a divergence. The
    // rows assume no ambient env var is named `1`, `0`, `?`, `*`, `-` or `@`.
    for (script, want) in [
        (r#"set -- a b; printf "%s\n" "[${#1}]""#, "[1]\n"),
        (r#"set -- a b; printf "%s\n" "[${#2}]""#, "[1]\n"),
        (r#"set -- a b; printf "%s\n" "[${#01}]""#, "[1]\n"),
        (r#"set -- a b; printf "%s\n" "[${#*}]""#, "[2]\n"),
        (r#"set -- a b; printf "%s\n" "[${#@}]""#, "[2]\n"),
        (r#"set -- a b; printf "%s\n" "[${#}]""#, "[2]\n"),
        (r#"set -- a b; printf "%s\n" "[${#?}]""#, "[1]\n"),
        (r#"set -- a b; printf "%s\n" "[${#0}]""#, "[2]\n"),
        (r#"set -- a b c; printf "%s\n" "[${#}]""#, "[3]\n"),
        (r#"set -- "a b"; printf "%s\n" "[${#1}]""#, "[3]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must answer at rc 0, stderr={err}");
        assert_eq!(out, want, "{script:?}");
    }
    // `${#$}` is the pid, so the row is a **property**: its number is the byte
    // length of `${$}` (host-dependent, never a fixed digit).
    let (out, err, code) = run(r#"printf "[%s][%s]" "${#$}" "${$}""#);
    assert_eq!(code, 0, "stderr={err}");
    let (length, pid) = out
        .trim_end()
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .and_then(|rest| rest.split_once("]["))
        .unwrap_or(("", ""));
    let count: usize = length.parse().unwrap();
    assert_eq!(
        count,
        pid.len(),
        "the count is the pid's byte length: {out}"
    );
    // The `set -u` face: a **bound** parameter no longer bails (bash prints at
    // rc 0), and `${#-}` measures the `u` flag.
    for (script, want) in [
        (r#"set -u; set -- a b; printf "%s\n" "[${#1}]""#, "[1]\n"),
        (r#"set -u; set -- a b; printf "%s\n" "[${#*}]""#, "[2]\n"),
        (r#"set -u; set -- a b; printf "%s\n" "[${#}]""#, "[2]\n"),
        (r#"set -u; printf "%s\n" "[${#-}]""#, "[1]\n"),
        (r#"set -u; printf "%s\n" "[${#0}]""#, "[2]\n"),
        (r#"set -u; printf "%s\n" "[${#?}]""#, "[1]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must answer at rc 0, stderr={err}");
        assert_eq!(out, want, "{script:?}");
    }
    // The out-of-range index is the one remaining nounset bail: bash reports
    // `2: unbound variable` and names the index verbatim.
    for (script, want) in [
        (
            r#"set -u; set -- a; printf "%s\n" "[${#2}]""#,
            "2: unbound variable",
        ),
        (
            r#"set -u; set -- a b; printf "%s\n" "[${#3}]""#,
            "3: unbound variable",
        ),
        (r#"set -u; printf "%s\n" "[${#1}]""#, "1: unbound variable"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
}

// --- positionals and word splitting are unchanged by the rule ---

#[test]
fn positional_concatenation_drops_out_of_range() {
    // `$1..` are the `set --` words in order, so `$3` is the out-of-range one:
    // out-of-range `$N` expands to empty on both, and the line matches bash.
    let (out, _err, code) = run(r#"set -- a b; echo "[$1$2$3]""#);
    assert_eq!(code, 0);
    assert_eq!(out, "[ab]\n");
}

#[test]
fn unset_word_drops_in_a_test() {
    // The unquoted word vanishes. `test -z` sees no argument (rc 0); `test -n`
    // sees the single word `-n`, which is a true non-empty string test (rc 0),
    // as in bash. A quoted unset word survives as one empty word, so `-n` is
    // false (rc 1) — bash-identical.
    let (out, _err, code) = run("[ -z $unset ]; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
    let (out, _err, code) = run("[ -n $unset ]; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
    let (out, _err, code) = run(r#"[ -n "$unset" ]; echo $?"#);
    assert_eq!(code, 0);
    assert_eq!(out, "1\n");
}

// --- accepted divergences: malformed braces stay literal ---

#[test]
fn empty_brace_name_stays_literal() {
    // bash rejects `${}` (`bad substitution`, rc 1); fdshell keeps it literal.
    let (out, _err, code) = run(r#"echo "[${}]""#);
    assert_eq!(code, 0);
    assert_eq!(out, "[${}]\n");
}

#[test]
fn empty_indirect_name_is_the_last_bg_pid() {
    // `${!}` is bash's last background pid (task #260): empty with none, and the
    // same `$!` value with a job — the pinned literal retires, at the same rc 0.
    let (out, err, code) = run(r#"echo "[${!}]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");
    let (out, err, code) = run(r#"echo "[${!}x]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[x]\n");
    // The value tracks `$!`, deterministically: a background job makes both the
    // same pid, so the two spellings agree inside one script.
    let (out, err, code) = run(r#"builtin true & test "${!}" = "$!" && echo same"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "same\n");
}

#[test]
fn nounset_bang_spellings_bail_without_a_job() {
    // Task #784: `${!}` and `$!` route through `bang_value`, so under `set -u`
    // with no background job both bail `!: unbound variable` at rc 1 (bash rc
    // 127 in `-c`, 1 in script mode; the `$!` spelling reports `$!:` in bash —
    // the accepted `$`-prefix report divergence). With a job both answer the
    // pid, and the assignment face aborts the same way (measured, not a
    // #771 conversion).
    for script in [
        r#"set -u; printf "[%s]" "${!}""#,
        r#"set -u; printf "[%s]" "$!""#,
        r#"set -u; r=${!}; printf "[%s]" "$r""#,
        r#"set -u; x=$!; printf "[%s]" "$x""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} stderr={err}");
        assert_eq!(out, "", "{script:?}");
        assert!(
            err.contains("!: unbound variable"),
            "{script:?} stderr={err}"
        );
    }
    let (out, err, code) = run(r#"builtin true & set -u; test "${!}" = "$!" && echo same"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "same\n");
}

#[test]
fn unclosed_brace_stays_literal() {
    // bash is a parse error (rc 2); fdshell keeps the text literal.
    let (out, _err, code) = run(r#"echo "[${x]""#);
    assert_eq!(code, 0);
    assert_eq!(out, "[${x]\n");
}

#[test]
fn escaped_dollar_stays_literal() {
    // The escape path is not a parameter substitution: an escaped `$` is
    // literal in bash too.
    let (out, _err, code) = run(r#"echo "x\$unset""#);
    assert_eq!(code, 0);
    assert_eq!(out, "x$unset\n");
}

#[test]
fn assignment_of_unset_uses_the_default_form() {
    // `x` becomes empty (not unset), so `${x:-unset}` prints the default.
    let (out, _err, code) = run(r#"x=$unset; echo "[${x:-unset}]""#);
    assert_eq!(code, 0);
    assert_eq!(out, "[unset]\n");
}

// Task #130: a `${ … }` region inside double quotes is one unit, so its inner
// quotes do not close the outer quote. The default value keeps its spaces
// (bash parity), the word stays one word, and the `;`/`&&` inside the region
// are data.
#[test]
fn quoted_brace_default_value_matches_bash() {
    let cases: &[(&str, &str)] = &[
        (r#"u=""; echo "[${u:-"z w"}]""#, "[z w]\n"),
        (r#"u=""; builtin printf "[%s]" "${u:-"z w"}""#, "[z w]"),
        (r#"echo "${u:-"a; b"}""#, "a; b\n"),
        (r#"echo "${u:-"a && b"}" && echo ok"#, "a && b\nok\n"),
        (
            r#"if echo "${u:-"a && b"}"; then echo yes; fi"#,
            "a && b\nyes\n",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(err, "", "{script:?} must report nothing, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
    }
}
/// Task #561 moves this row to bash parity: the word of a colon operator is a
/// word, so the nested `$( … )` — scanned as one unit by #130 (one word, exit 0,
/// no parse error) — now runs as part of the word's expansion. bash prints
/// `xp qy` for the same script.
#[test]
fn nested_paren_inside_a_brace_region_is_expanded() {
    let (out, err, code) = run(r#"echo "x${u:-"$(echo "p q")"}y""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(err, "");
    assert_eq!(out, "xp qy\n");
}

// bash rejects a target that is not a name at rc 1 (`a b: invalid variable
// name` / `a-b: invalid variable name`); the shared target lookup validates the
// target on every face (task #260), so fdshell reports the same wording now.
#[test]
fn indirect_target_that_is_not_a_name_errors() {
    for script in [r#"p="a b"; echo "[${!p}]""#, r#"p=a-b; echo "[${!p}]""#] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        let want = if script.contains("a-b") {
            "a-b: invalid variable name"
        } else {
            "a b: invalid variable name"
        };
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
}

// `-` is a parameter name, so the target resolves through `$-` (task #260):
// bash prints its own flags `[hBc]` at rc 0, and fdshell prints its option
// flags — empty by default (divergence D2) — so the expansion stays empty at
// rc 0. The row keeps its shape; only its reason changed.
#[test]
fn indirect_target_that_is_the_dash_name_is_empty() {
    let (out, err, code) = run(r#"p="-"; echo "[${!p}]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");
    assert_eq!(err, "");
    // The same target under `set -u` is still a value, never an unbound report:
    // a parameter is always bound, and `$-` renders fdshell's own flags — `u`
    // once `set -u` is on (divergence D2's face).
    let (out, err, code) = run(r#"p="-"; set -u; printf "[%s]" "${!p}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[u]");
}

// --- task #176: `${!name}` inside the colon operators ---

#[test]
fn indirect_with_colon_operators() {
    // The reference resolves to the target's value; only `:+` takes the word
    // (its target is set and non-empty) and `:=` has nothing to write, so `x`
    // keeps `abcabc`. Measured against bash 5.3.9.
    let (out, err, code) = run(
        r#"x=abcabc; v=x; r0=${!v:-z}; r1=${!v:+z}; r2=${!v:?m}; r3=${!v:=q}; r4=${!v}; printf "[%s]" "$r0" "$r1" "$r2" "$r3" "$r4"; printf "|x=%s" "$x""#,
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abcabc][z][abcabc][abcabc][abcabc]|x=abcabc");
}

#[test]
fn indirect_assign_writes_the_indirect_target() {
    // `:=` writes the parameter the reference points at, never the `!` body:
    // an empty target is filled, an unset one is created, a set one is left
    // alone, and the reference variable keeps its own value in all three.
    let cases: &[(&str, &str)] = &[
        (
            r#"x=; v=x; r=${!v:=q}; printf "[%s][%s][%s]" "$r" "$x" "$v""#,
            "[q][q][x]",
        ),
        (
            r#"v=y; r=${!v:=q}; printf "[%s][%s][%s]" "$r" "$y" "$v""#,
            "[q][q][y]",
        ),
        (
            r#"x=abc; v=x; r=${!v:=q}; printf "[%s][%s][%s]" "$r" "$x" "$v""#,
            "[abc][abc][x]",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must assign, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
    }
}

#[test]
fn indirect_colon_family_stays_nounset_exempt() {
    // The colon family carries its own word, so `set -u` never bails: an unset
    // target yields the word, and `:=` assigns at rc 0. The pattern family
    // bails on the same input (`nounset_bails_a_pattern_parameter`).
    let cases: &[(&str, &str)] = &[
        (r#"set -u; v=undef_target; printf "[%s]" "${!v:-z}""#, "[z]"),
        (
            r#"set -u; x=; v=x; printf "[%s][%s]" "${!v:-z}" "${!v:+z}""#,
            "[z][]",
        ),
        (
            r#"set -u; x=; v=x; r=${!v:=q}; printf "[%s][%s]" "$r" "$x""#,
            "[q][q]",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
    }
}

#[test]
fn indirect_bare_plus_counts_an_empty_target_as_set() {
    // Task #256, case 2 — parity, measured against bash 5.3.20 on 2026-12-11.
    // bash counts the empty indirect expansion as set-and-non-empty for the
    // **bare** `+` but not for `:+`; fdshell reproduces it through the spelling
    // rule (`op.null_counts_as_unset()`, `param_op/colon.rs::arm_value`) acting
    // on the indirect value `Some("")`, so both spellings match bash with and
    // without `set -u`. The task's prediction that the bare row diverged in
    // value (fdshell `[]`) was wrong against the merged code. The non-empty
    // control rows prove the arm runs (LESSONS: an empty expansion asserts
    // nothing without a bound non-empty probe).
    for (script, want) in [
        (r#"set -u; x=; v=x; r=${!v+q}; printf "[%s]" "$r""#, "[q]"),
        (r#"x=; v=x; r=${!v+q}; printf "[%s]" "$r""#, "[q]"),
        (r#"set -u; x=; v=x; r=${!v:+q}; printf "[%s]" "$r""#, "[]"),
        (r#"x=; v=x; r=${!v:+q}; printf "[%s]" "$r""#, "[]"),
        (r#"set -u; x=ab; v=x; r=${!v+q}; printf "[%s]" "$r""#, "[q]"),
        (r#"x=ab; v=x; r=${!v:+q}; printf "[%s]" "$r""#, "[q]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
    }
}

#[test]
fn indirect_colon_unresolvable_reference_errors() {
    // An unbound name names no target (`undef: invalid indirect expansion`), and
    // a name bound to the empty string names one that is not a name either
    // (`: invalid variable name`, task #260): the word does not rescue either,
    // rc 1 in both (bash `-c` prints 127, the script rc is 1).
    let bails: &[(&str, &str)] = &[
        (
            r#"printf "[%s]" "${!undef:-z}""#,
            "undef: invalid indirect expansion",
        ),
        (
            r#"set -u; printf "[%s]" "${!undef:-z}""#,
            "undef: invalid indirect expansion",
        ),
        (
            r#"p=""; printf "[%s]" "${!p:-z}""#,
            ": invalid variable name",
        ),
        (
            r#"set -u; p=""; printf "[%s]" "${!p:-z}""#,
            ": invalid variable name",
        ),
    ];
    for (script, want) in bails {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
    // `:=` resolves its write target first and assigns nothing — the failure
    // converts (task #771), so the printf runs and `r` stays unset.
    for script in [
        r#"p=""; r=${!p:=q}; printf "never""#,
        r#"set -u; p=""; r=${!p:=q}; printf "never""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} stderr={err}");
        assert_eq!(out, "never", "{script:?}: nothing was assigned");
        assert!(
            err.contains(": invalid variable name"),
            "{script:?} stderr={err}"
        );
    }
}

// bash rejects the non-name target on the colon face too (`a b: invalid
// variable name`, `a-b: invalid variable name`, rc 1); the target validation of
// task #260 makes fdshell report the same wording instead of taking the word.
#[test]
fn indirect_target_that_is_not_a_name_with_a_word() {
    for (script, want) in [
        (
            r#"p="a b"; printf "[%s]" "${!p:-z}""#,
            "a b: invalid variable name",
        ),
        (
            r#"p=a-b; printf "[%s]" "${!p:-z}""#,
            "a-b: invalid variable name",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
}

// The **write** face of the same target (task #260): the shared lookup validates
// it, so `:=` and its bare spelling `=` report `a b: invalid variable name` at
// rc 1 and write nothing, where bash answers the same wording at rc 1. (Task
// #258 pinned the divergence this replaces: the store used to take a variable
// literally named `a b` and print `[q]` at rc 0.)
#[test]
fn indirect_target_that_is_not_a_name_on_the_write_face() {
    for (script, want) in [
        (
            r#"p="a b"; r=${!p:=q}; printf "[%s]" "$r""#,
            "a b: invalid variable name",
        ),
        (
            r#"p=a-b; r=${!p:=q}; printf "[%s]" "$r""#,
            "a-b: invalid variable name",
        ),
        (
            r#"p="a b"; r=${!p=q}; printf "[%s]" "$r""#,
            "a b: invalid variable name",
        ),
    ] {
        // The write face's failure converts (task #771): the printf runs and
        // `r` stays unset, so the row prints `[]`.
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} stderr={err}");
        assert_eq!(out, "[]", "{script:?}: nothing was assigned");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
    // The `set -u` twin: the converted assignment leaves `r` unset, and the
    // printf's `$r` read bails the child's substitution (#798's family) — the
    // run ends at rc 1 with the report above it.
    let (out, err, code) = run(r#"set -u; p="a b"; r=${!p:=q}; printf "[%s]" "$r""#);
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "");
    assert!(err.contains("a b: invalid variable name"), "stderr={err}");
}

// The degenerate name `!` is the parameter `$!` itself (task #742, bash 5.3.20
// measured 2026-12-17): with no job `!` is unset — `:-` takes the word, `:+`
// prints nothing, with and without `set -u` — and `:=`/`=` reports bash's
// `$!: cannot assign in this way` and converts (task #771) instead of storing a
// variable named `!`. The `?` at index 1 behind the `!` is the indirect name's
// own byte (task
// #260): the scan opens no operator, so `${!?m}` reads as the reference `!?m`
// whose name is unbound — bash rejects the whole form (`bad substitution`, rc
// 1) and fdshell keeps the rc with its own message.
#[test]
fn degenerate_empty_indirect_name_with_colon_operators() {
    for script in [
        r#"printf "[%s][%s]" "${!:-z}" "${!:+z}""#,
        r#"set -u; printf "[%s][%s]" "${!:-z}" "${!:+z}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(&out, "[z][]", "{script:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
    }
    let (out, err, code) = run(r#"printf "[%s]" "${!?m}""#);
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "");
    assert!(
        err.contains("?m: invalid indirect expansion"),
        "stderr={err}"
    );
    // The `:=` face retires the rc-0 store: bash's `cannot assign` at rc 1,
    // and the failed assignment leaves `r` unset — fdshell's report converts
    // (task #771), so the printf runs and answers `[]`.
    let (out, err, code) = run(r#"r=${!:=z}; printf "[%s]" "$r""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]");
    assert!(err.contains("!: cannot assign in this way"), "stderr={err}");
    let (out, err, code) = run(r#"r=${!=z}; printf "[%s]" "$r""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]");
    assert!(err.contains("!: cannot assign in this way"), "stderr={err}");
}

// The with-job rows of the degenerate name (task #742, bash 5.3.20 measured
// 2026-12-17): a background job makes `!` the pid through every operator —
// `:-`/`-`/`=`/`:=` answer it, `+`/`:+` answer their word — and `:=`/`=` write
// nothing (the value wins), so `r=${!=z}` leaves `r` the pid like bash's. The
// length arm measures the pid, and the pattern family's nounset bail names `!`
// as bash's `!: unbound variable` does (the rc-1-vs-127 `-c` class is the
// established #172 family).
#[test]
fn degenerate_name_is_the_parameter_with_a_background_job() {
    for script in [
        r#"builtin true & test "${!:-z}" = "$!" && echo same"#,
        r#"builtin true & test "${!-q}" = "$!" && echo same"#,
        r#"builtin true & test "${!=z}" = "$!" && echo same"#,
        r#"builtin true & test "${!+z}" = "z" && echo same"#,
        r#"builtin true & test "${!:+z}" = "z" && echo same"#,
        r#"builtin true & r=${!=z}; test "$r" = "$!" && echo same"#,
        r#"builtin true & x=$!; test "${#!}" = "${#x}" && echo same"#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} stderr={err}");
        assert_eq!(&out, "same\n", "{script:?}");
    }
    let (out, err, code) = run(r#"set -u; printf "[%s]" "${!^^}""#);
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "");
    assert!(err.contains("!: unbound variable"), "stderr={err}");
}

// The pattern family's counterpart of the row above (task #260, measured bash
// 5.3.20 on 2026-12-11; `%` re-measured for task #784). A `#` or `?` at index 1
// behind the `!` is the indirect name's own byte, so `${!#a}` still reaches the
// `!` dispatch and bails rc 1 naming the swallowed body — bash rejects it as
// `bad substitution` at rc 1 (the rc agrees; the wording is the #172 class).
// The `%` spellings now open the suffix arm on the parameter `!` itself
// (task #784): with no job the value is empty (`[]` rc 0, and
// `!: unbound variable` rc 1 under `set -u` — bash rc 127 in `-c`), with a job
// the pid (the pattern does not match the digits), and the empty word
// `${!%}` / `${!%%}` leaves the value whole. The doubled spellings reach bash
// parity: `${!##a}` is `${!#}` (the argc indirection) with the **short** `#`
// arm, so `set -- p q` → `[q]` and `set -- ax ay` → `[y]`, and with no
// positional the target is `$0`.
#[test]
fn empty_indirect_name_with_a_pattern_operator_rows() {
    // The write face's failure converts (task #771): the printf runs and
    // `r` stays unset, so the row prints `[]`.
    let script = r#"r=${!#a}; printf "[%s]" "$r""#;
    let (out, err, code) = run(script);
    assert_eq!(code, 0, "{script:?} stderr={err}");
    assert_eq!(out, "[]", "{script:?}: nothing was assigned");
    assert!(
        err.contains("#a: invalid indirect expansion"),
        "{script:?} stderr={err}"
    );
    // The `%`/`%%` no-bg rows now succeed, so they belong in the rc-0 table:
    // `a` matches no digit, and an empty pattern strips nothing.
    for script in [
        r#"printf "[%s]" "${!%a}""#,
        r#"printf "[%s]" "${!%%a}""#,
        r#"printf "[%s]" "${!%}""#,
        r#"printf "[%s]" "${!%%}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} stderr={err}");
        assert_eq!(out, "[]", "{script:?}");
        assert_eq!(err, "", "{script:?} stderr={err}");
    }
    for script in [
        r#"builtin true & test "${!%a}" = "$!" && echo same"#,
        r#"builtin true & test "${!%%a}" = "$!" && echo same"#,
        r#"builtin true & test "${!%}" = "$!" && echo same"#,
        r#"builtin true & test "${!%%}" = "$!" && echo same"#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} stderr={err}");
        assert_eq!(out, "same\n", "{script:?}");
    }
    for script in [
        r#"set -u; printf "[%s]" "${!%a}""#,
        r#"set -u; printf "[%s]" "${!%%a}""#,
        r#"set -u; printf "[%s]" "${!%}""#,
        r#"set -u; printf "[%s]" "${!%%}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} stderr={err}");
        assert_eq!(out, "", "{script:?}");
        assert!(
            err.contains("!: unbound variable"),
            "{script:?} stderr={err}"
        );
    }
    // The `set -u` twin of the `#` bail: the converted assignment leaves `r`
    // unset, and the printf's `$r` read then bails the child's substitution —
    // the nounset fatality (#798's family), so the run ends at rc 1 with the
    // report above it.
    let (out, err, code) = run(r#"set -u; r=${!#a}; printf "[%s]" "$r""#);
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "");
    assert!(
        err.contains("#a: invalid indirect expansion"),
        "stderr={err}"
    );
    // The `${!#}` argc indirection rows are bash parity now: `${!#}` is the
    // positional count, so the target is a positional index.
    for (script, want) in [
        (r#"set -- p q; r=${!##a}; printf "[%s]" "$r""#, "[q]"),
        (r#"set -- ax ay; r=${!##a}; printf "[%s]" "$r""#, "[y]"),
        (r#"set -- aaa; r=${!##*}; printf "[%s]" "$r""#, "[aaa]"),
        (r#"r=${!##a}; printf "[%s]" "$r""#, "[sh]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
    }
}

#[test]
fn double_bang_indirect_bails() {
    // Task #784: `${!!}` is bash's `bad substitution` (rc 1) on every face —
    // bare, colon, assign and attribute — with or without a job and under
    // `set -u`; fdshell bails rc 1 with `!: invalid indirect expansion`
    // (master's wording, the #172 class). The `indirect_target` guard owns it.
    for script in [
        r#"printf "[%s]" "${!!}""#,
        r#"builtin true & printf "[%s]" "${!!}""#,
        r#"set -u; printf "[%s]" "${!!}""#,
        r#"builtin true & set -u; printf "[%s]" "${!!}""#,
        r#"printf "[%s]" "${!!:-z}""#,
        r#"printf "[%s]" "${!!:=z}""#,
        r#"printf "[%s]" "${!!@a}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} stderr={err}");
        assert_eq!(out, "", "{script:?}");
        assert!(
            err.contains("!: invalid indirect expansion"),
            "{script:?} stderr={err}"
        );
    }
}

// The write face of an indirect target that names a parameter (task #260): the
// target resolves through the parameter layer, so `:=` prints the parameter's
// own value at rc 0 — `p=1` prints `[a]` and `p="#"` prints `[0]`, as bash does.
// `-` and `@` keep their own values empty (fdshell's flags are empty by default,
// divergence D2), so the arm still refuses them at rc 1, where bash answers
// `[hBc]` for `-` and `@: invalid variable name` for `@` — the wording is
// fdshell's, the rc is not.
#[test]
fn indirect_target_naming_a_parameter_resolves() {
    for (script, want) in [
        (r#"set -- a b c; p=1; printf "[%s]" "${!p:=q}""#, "[a]"),
        (
            r#"set -- a b c; p=1; set -u; printf "[%s]" "${!p:=q}""#,
            "[a]",
        ),
        (r##"p="#"; printf "[%s]" "${!p:=q}""##, "[0]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
    }
    for (script, want) in [
        (
            r#"p="-"; printf "[%s]" "${!p:=q}""#,
            "-: cannot assign in this way",
        ),
        (
            r#"p="@"; printf "[%s]" "${!p:=q}""#,
            "@: cannot assign in this way",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(
            out, "",
            "{script:?} must print nothing, so nothing was assigned"
        );
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
    // The read face of the same target: the positional resolves now, so `:-` has
    // its value and `:+` takes the word — `[a][z]`, as bash measures.
    let (out, err, code) = run(r#"set -- a b c; p=1; printf "[%s][%s]" "${!p:-z}" "${!p:+z}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(
        out, "[a][z]",
        "the target resolves through the parameter layer"
    );
}

// Task #260: both sides of `${!name}` resolve through the parameter layer, so
// the **name** may be a parameter (`${!#}` is the argc indirection, `${!?}` is
// `$?`'s target) and the **target** its value names (`v=1` is positional 1).
// Every row is measured against bash 5.3.20 on this host (2026-12-11).
#[test]
fn indirect_name_and_target_resolve_through_the_parameter_layer() {
    for (script, want) in [
        (r#"set -- a b c; printf "[%s]" "${!#}""#, "[c]"),
        // With no positional the target is `$0`, fdshell's program name.
        (r#"set --; printf "[%s]" "${!#}""#, "[sh]"),
        (r#"set -- a b c; printf "[%s]" "${!?}""#, "[sh]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
    }
    // `@`/`*` render the positional join, which is not a name: bash's wording.
    for script in [
        r#"set -- a b c; printf "[%s]" "${!@}""#,
        r#"set -- a b c; printf "[%s]" "${!*}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(
            err.contains("a b c: invalid variable name"),
            "{script:?} stderr={err}"
        );
    }
    // An out-of-range positional name is an unset parameter: empty at rc 0, and
    // under `set -u` the bail names the whole body, as bash's does.
    for script in [
        r#"set --; printf "[%s]" "${!1}""#,
        r#"set --; printf "[%s]" "${!9}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(out, "[]", "{script:?}");
    }
    let (out, err, code) = run(r#"set --; set -u; printf "[%s]" "${!1}""#);
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "", "the bail prints nothing");
    assert!(err.contains("!1: unbound variable"), "stderr={err}");
    // A positional whose value is not a name takes the same validation as any
    // other target.
    let (out, err, code) = run(r#"set -- ""; printf "[%s]" "${!1}""#);
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "", "the bail prints nothing");
    assert!(err.contains(": invalid variable name"), "stderr={err}");
    // A target that is not a valid variable name is rejected on every face; a
    // valid one that is unset expands to empty.
    for (script, want) in [
        (
            r#"v=1a; printf "[%s]" "${!v}""#,
            "1a: invalid variable name",
        ),
        (
            r#"v=a.b; printf "[%s]" "${!v}""#,
            "a.b: invalid variable name",
        ),
        (r#"v=é; printf "[%s]" "${!v}""#, "é: invalid variable name"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
    for script in [
        r#"v=a1; printf "[%s]" "${!v}""#,
        r#"v=_x; printf "[%s]" "${!v}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(out, "[]", "{script:?}");
    }
    // `${!$}` keeps its divergence: `$` renders the pid, so the target is an
    // out-of-range positional and the expansion is empty at rc 0, where bash
    // rejects the form (`bad substitution`, rc 1).
    let (out, err, code) = run(r#"echo "[${!$}]""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]\n");
    // A gate-claimed name answers the draw through the target layer (the seeded
    // row is `tests/random.rs::the_indirect_arm_answers_the_draw`).
    let (out, err, code) = run(r#"n=RANDOM; printf "[%s]" "${!n}""#);
    assert_eq!(code, 0, "stderr={err}");
    let digits = out
        .trim_end()
        .trim_matches(|c: char| c == '[' || c == ']')
        .bytes()
        .all(|b| b.is_ascii_digit());
    assert!(digits, "the draw is a digit run: {out:?}");
}

// --- task #177: positional and special parameters in the shared lookup ---

/// `set -u` bails an out-of-range positional in the plain and pattern families
/// and names the index, exactly as bash does; the colon family keeps its
/// exemption because its own word supplies the value.
#[test]
fn braced_positional_family_nounset() {
    for (script, want) in [
        (
            r#"set -- a; set -u; printf "[%s]" "${2}""#,
            "2: unbound variable",
        ),
        (
            r#"set -- a; set -u; printf "[%s]" "${2#x}""#,
            "2: unbound variable",
        ),
        (
            r#"set -- a; set -u; printf "[%s]" "${2:?}""#,
            "2: parameter null or not set",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
    for (script, want) in [
        (r#"set -- a; set -u; printf "[%s]" "${2:-z}""#, "[z]"),
        (r#"set -- a; set -u; printf "[%s]" "${2:+p}""#, "[]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
    }
}

/// `$0` and every single-byte special are always bound: `set -u` never reports
/// them, and the expansion is their value (bash: `huBc` for `${-}`; fdshell
/// renders its own option flags, empty by default — divergence D2).
#[test]
fn braced_specials_are_never_unbound() {
    // Task #854: `"${@}"` with no positionals yields no word at all, so the
    // first row has four fields, not five; `"${*}"` keeps its one empty word.
    let (out, err, code) = run(r#"set --; printf "[%s]" "${0}" "${?}" "${@}" "${*}" "${-}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[sh][0][][]");
    let (out, err, code) =
        run(r#"set --; set -u; printf "[%s]" "${0}" "${?}" "${@}" "${*}" "${-}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[sh][0][][u]");
    // Divergence D2's `:?` face: fdshell's flag bytes are empty by default, so
    // `${-}` is an empty parameter and `:?` bails at rc 1 where bash (whose
    // `$-` is `hBc`) prints its flags at rc 0.
    let (out, err, code) = run(r#"printf "[%s]" "${-:?m}""#);
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "", "the bail prints nothing");
    assert!(err.contains("-: m"), "stderr={err}");
}

/// Accepted divergences (task #177), each pinned with its rc:
/// * D3 — bash prefixes the assignment message with `$` (`$5: cannot assign in
///   this way`), fdshell names the parameter (`5: cannot assign in this way`).
/// * D5 — a digit run too large for `usize` keeps fdshell's `TooLarge` bail
///   (rc 1) in the braced form, where bash expands it to empty at rc 0.
///
/// D4 (the indirect target keeping the plain-name lookup) is closed by task
/// #260: the target resolves through the parameter layer, so `v=1; ${!v}` is
/// positional 1 — the last row is parity now.
#[test]
fn braced_parameter_assignment_divergences() {
    // The write face's report converts (task #771): the printf runs.
    let (out, err, code) = run(r#"set -- a b c; r=${5:=q}; printf "never""#);
    assert_eq!(out, "never", "stderr={err}");
    assert_eq!(code, 0, "stderr={err}");
    assert!(err.contains("5: cannot assign in this way"), "stderr={err}");
    let (out, err, code) = run(r#"set -- a b c; set -u; printf "[%s]" "${99999999999999999999}""#);
    assert_eq!(out, "", "stderr={err}");
    assert_eq!(code, 1, "stderr={err}");
    assert!(
        err.contains("index or value too large for type"),
        "stderr={err}"
    );
    let (out, err, code) = run(r#"set -- a b c; v=1; r=${!v}; printf "[%s]" "$r""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a]");
}

// --- task #561: the word of a colon operator goes through the word pipeline ---

/// Every expectation is bash 5.3.9's own output for the same script (`HOME` is
/// set inside the script so no row depends on the ambient home). The word of
/// `:-` / `:=` / `:+` / `:?` goes through the ordinary pipeline — command
/// substitution, parameter and arithmetic expansion, tilde, escapes — and the
/// word's own quote bits govern its expansion: `"${u:=a\ b}"` keeps the
/// backslash (POSIX #2.2.2), `"${u:=~/x}"` keeps the tilde literal, while the
/// unquoted spellings fold the escape and expand the tilde. `:?` expands its
/// message word **unquoted** even inside a quoted reference, so its rows show
/// the folded and expanded forms.
#[test]
fn colon_word_expansion_matches_bash() {
    for (script, want) in [
        (r#"u=; printf "%s" "${u:=$(printf hi)}""#, "hi"),
        (r#"u=; printf "%s" ${u:=$(printf hi)}"#, "hi"),
        (r#"v=V; u=; printf "%s" "${u:=$v}""#, "V"),
        (r#"u=; printf "%s" "${u:=$((1+2))}""#, "3"),
        (r#"u=; v=V; printf "%s" "${u:-$(printf hi)}""#, "hi"),
        (r#"v=V; u=; printf "%s" "${v:-$(printf hi)}""#, "V"),
        (r#"v=V; u=; printf "%s" "${v:+$(printf hi)}""#, "hi"),
        (r#"u=; v=V; printf "%s" "${u:+$(printf hi)}""#, ""),
        (r#"u=; printf "%s" "${u:=a\ b}""#, "a\\ b"),
        (r#"HOME=/h; u=; printf "%s" "${u:=~/x}""#, "~/x"),
        (r#"HOME=/h; u=; printf "%s" ${u:=~/x}"#, "/h/x"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script:?}: stderr={err}");
    }
    for (script, want) in [
        (r#"u=; printf "%s" "${u:?$(printf boom)}""#, "u: boom"),
        (r#"HOME=/h; u=; printf "%s" "${u:?~}""#, "u: /h"),
        (r#"u=; printf "%s" "${u:?a\ b}""#, "u: a b"),
        (r#"u=; printf "%s" ${u:?""}"#, "u: "),
        (r#"HOME=/h; u=; printf "%s" ${u:?~""}"#, "u: ~"),
        (r#"u=; printf "%s" "${u:?$(true)}""#, "u: "),
        // Task #571: the quoted spellings of the two `""` rows — the body scan
        // now records the empty pair's zero-byte span, so both messages match
        // bash (`''` too, since #156 made the span opaque).
        (r#"u=; printf "%s" "${u:?""}""#, "u: "),
        (r#"HOME=/h; u=; printf "%s" "${u:?~""}""#, "u: ~"),
        (r#"u=; printf "%s" "${u:?''}""#, "u: "),
        (r#"HOME=/h; u=; printf "%s" "${u:?~''}""#, "u: ~"),
    ] {
        // bash exits 127 with the same message; fdshell bails at its own status.
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
    // The empty message is bash's own: `u: ` and nothing behind it. The bare
    // `contains("u: ")` above cannot tell it from the default, so the two
    // empty-word rows assert the default's words are **absent**.
    for script in [
        r#"u=; printf "%s" "${u:?""}""#,
        r#"u=; printf "%s" "${u:?''}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains("u: "), "{script:?} stderr={err}");
        assert!(
            !err.contains("parameter null"),
            "{script:?} must use the empty message, stderr={err}"
        );
    }
    // The one core row that stays divergent: a **quoted** space inside a
    // substitution written in a region body. bash has one word `a b`; the parser
    // strips the region body's quote bytes (documented divergence, pinned by
    // `tests/quotes.rs::region_body_drops_the_span_quote_bytes`), so the child
    // runs `printf a b` and only the first line comes back.
    let (out, err, code) = run(r#"u=; printf "%s" "${u:=$(printf "a b")}""#);
    assert_eq!((out.as_str(), code), ("a", 0), "stderr={err}");
}

/// `:=` stores the **expanded** word, so the parameter and the reference agree
/// (bash's values; `HOME` is set inside the script). Persistence is pinned inside
/// one command: `:=` across separate commands is task #153.
#[test]
fn colon_assign_stores_the_expanded_scalar() {
    for (script, want) in [
        (
            r#"u=; w=${u:=$(printf hi)}; printf "%s %s" "$u" "$w""#,
            "hi hi",
        ),
        (
            r#"HOME=/h; u=; w=${u:=~/x}; printf "%s %s" "$u" "$w""#,
            "/h/x /h/x",
        ),
        (
            r#"u=; w=${u:=a\ b}; printf "<%s><%s>" "$u" "$w""#,
            "<a b><a b>",
        ),
        (r#"u=; v=V; w=${u:=$v}; printf "%s %s" "$u" "$w""#, "V V"),
        (
            r#"u=; w=${u:='$v'}; printf "<%s> <%s>" "$u" "$w""#,
            "<$v> <$v>",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script:?}: stderr={err}");
    }
    // The cross-command row, now bash's own: the arm's write is made in the forked
    // child that expands `printf`'s words, and the child reports it to the parent
    // (task #153), so the second `printf` sees `u=x` exactly as bash does.
    let (out, err, code) = run(r#"u=; printf "%s" "${u:=x}"; printf "u=%s" "$u""#);
    assert_eq!((out.as_str(), code), ("xu=x", 0), "stderr={err}");
}

/// bash does not expand the word of an arm that does not take it, so `set -u`
/// never sees an unbound name inside it; when the arm does take the word, the
/// word's own name bails. bash reports the same messages and exits 127, fdshell
/// bails at its own status (task #177's convention).
#[test]
fn colon_word_expansion_is_lazy_under_nounset() {
    for (script, want) in [
        (r#"set -u; v=V; printf "%s" "${v:-$nope}""#, "V"),
        (r#"set -u; u=; printf "%s" "${u:+$nope}""#, ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script:?}: stderr={err}");
    }
    for (script, want) in [
        (
            r#"set -u; u=; printf "%s" "${u:-$nope}""#,
            "nope: unbound variable",
        ),
        (
            r#"set -u; u=; printf "%s" "${u:?$nope}""#,
            "nope: unbound variable",
        ),
        (r#"set -u; printf "%s" "${u:?boom}""#, "u: boom"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
}

/// A command substitution in the word runs, so it leaves its status behind for
/// the rest of the word. bash's values, rc 0 in both shells (`false` resolves to
/// a program that exits 0 in this environment, which is why the last row is
/// `<0> rc=0` in both).
#[test]
fn colon_word_command_substitution_updates_dollar_question() {
    for (script, want) in [
        (
            r#"u=; printf "<%s> rc=%s" "${u:=$(false)}" "$?""#,
            "<> rc=1",
        ),
        (
            r#"u=; printf "<%s> rc=%s" "${u:=$(exit 3)}" "$?""#,
            "<> rc=3",
        ),
        (
            r#"v=V; u=; printf "<%s> rc=%s" "${v:+$(exit 3)}" "$?""#,
            "<> rc=3",
        ),
        (
            r#"false; u=; printf "<%s> rc=%s" "${u:=$?}" "$?""#,
            "<0> rc=0",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script:?}: stderr={err}");
    }
}

/// `set -- a b` in bash. `:-` keeps the argument join, so a quoted word still
/// cuts two words and an unquoted one splits after the IFS join; `:=` joins into
/// the one scalar it stores; the `:?` message space-joins whatever the `IFS` is.
/// The braced rows (task #853) take the same scalar arms as the unbraced ones:
/// `${@}` space-joins whatever the `IFS` is and `${*}` joins on its first byte,
/// concatenating on an empty one. Every row matches bash.
#[test]
fn colon_word_positional_join_rows() {
    for (script, want) in [
        (r#"set -- a b; u=; printf "<%s>" "${u:-$@}""#, "<a><b>"),
        (r#"set -- a b; u=; printf "<%s>" ${u:-$@}"#, "<a><b>"),
        (r#"set -- a b; u=; printf "<%s>" "${u:=$@}""#, "<a b>"),
        (r#"set -- a b; u=; printf "<%s>" ${u:=$@}"#, "<a><b>"),
        (
            r#"set -- a b; u=; printf "%s|%s" "${u:=$@}" "$u""#,
            "a b|a b",
        ),
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" "${u:=$*}""#,
            "<a,b>",
        ),
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" "${u:-$*}""#,
            "<a,b>",
        ),
        (r#"set -- a b; u=; printf "<%s>" "${u:-$*}""#, "<a b>"),
        (r#"set -- a ""; u=; printf "<%s>" "${u:-$@}""#, "<a><>"),
        (r#"set -- a ""; u=; printf "<%s>" "${u:=$@}""#, "<a >"),
        // Braced `:=` (task #853): `${@}` space-joins whatever the `IFS` is,
        // quoted or not, and `${*}` joins on its first byte, concatenating
        // on an empty `IFS`.
        (r#"set -- a b; u=; printf "<%s>" "${u:=${@}}""#, "<a b>"),
        (r#"set -- a b; u=; printf "<%s>" ${u:=${@}}"#, "<a><b>"),
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" "${u:=${@}}""#,
            "<a b>",
        ),
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" "${u:=${*}}""#,
            "<a,b>",
        ),
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" ${u:=${*}}"#,
            "<a><b>",
        ),
        (r#"set -- a b; IFS=; u=; printf "<%s>" ${u:=${*}}"#, "<ab>"),
        (
            r#"set -- a b; IFS=; u=; printf "<%s>" "${u:=${*}}""#,
            "<ab>",
        ),
        (r#"set -- a b; IFS=; u=; printf "<%s>" ${u:=${@}}"#, "<a b>"),
        (
            r#"set -- a b; IFS=,; u=; printf "%s|%s" "${u:=${@}}" "$u""#,
            "a b|a b",
        ),
        // A trailing empty positional keeps its joiner (task #853).
        (
            r#"set -- a ""; IFS=,; u=; printf "<%s>" "${u:=${@}}""#,
            "<a >",
        ),
        (
            r#"set -- a ""; IFS=,; u=; printf "<%s>" "${u:=${*}}""#,
            "<a,>",
        ),
        // A set parameter keeps its value: the word is not expanded.
        (
            r#"set -- a b; IFS=,; u=set; printf "<%s>" "${u:=${@}}""#,
            "<set>",
        ),
        // A quoted nested spelling joins the same way (task #853).
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" "${u:="${@}"}""#,
            "<a b>",
        ),
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" "${u:="${*}"}""#,
            "<a,b>",
        ),
        // The non-colon `=` twin joins like the colon one (task #853).
        (
            r#"set -- a b; IFS=,; unset u; printf "<%s>" "${u=${@}}""#,
            "<a b>",
        ),
        (
            r#"set -- a b; IFS=,; unset u; printf "<%s>" "${u=${*}}""#,
            "<a,b>",
        ),
        // `:-` / `:+` keep the argument join (task #795, control rows).
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" "${u:-${@}}""#,
            "<a><b>",
        ),
        (
            r#"set -- a b; IFS=,; u=; printf "<%s>" "${u:-${*}}""#,
            "<a,b>",
        ),
        (
            r#"set -- a b; IFS=,; u=set; printf "<%s>" "${u:+${@}}""#,
            "<a><b>",
        ),
        (
            r#"set -- a b; IFS=,; u=set; printf "<%s>" "${u:+${*}}""#,
            "<a,b>",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script:?}: stderr={err}");
    }
    for (script, want) in [
        (r#"set -- a b; u=; printf "%s" "${u:?$@}""#, "u: a b"),
        (r#"set -- a b; IFS=,; u=; printf "%s" "${u:?$*}""#, "u: a b"),
        // Braced `:?` (task #853): both spellings space-join the message
        // whatever the `IFS` is.
        (r#"set -- a b; u=; printf "%s" "${u:?${@}}""#, "u: a b"),
        (
            r#"set -- a b; IFS=,; u=; printf "%s" "${u:?${@}}""#,
            "u: a b",
        ),
        (
            r#"set -- a b; IFS=,; u=; printf "%s" "${u:?${*}}""#,
            "u: a b",
        ),
        (
            r#"set -- a b; IFS=; u=; printf "%s" "${u:?${*}}""#,
            "u: a b",
        ),
        // The non-colon `?` twin space-joins the message too (task #853).
        (
            r#"set -- a b; IFS=,; unset u; printf "%s" "${u?${@}}""#,
            "u: a b",
        ),
        (
            r#"set -- a b; IFS=,; unset u; printf "%s" "${u?${*}}""#,
            "u: a b",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err}");
    }
}

/// Task #174: the body scanner keeps nested `$( … )` and backtick spans whole,
/// so the region closes at its own `}` and the word's expansion runs — these
/// rows are bash parity. The word-level truncation guard is pinned by
/// `substitute::tests::colon_word_truncated_paren_prints_verbatim` and
/// `param_op::word::truncated::tests` (the scanner now catches an unclosed
/// region before any arm runs, so the guard only fires on direct feeds).
#[test]
fn colon_word_truncated_nested_substitution_is_expanded() {
    // Task #174: the body scanner keeps the `$( … )` / backtick span whole, so
    // the region ends at its own `}` and the nested substitution runs (bash's
    // `<}>` for both spellings, re-measured).
    let (out, err, code) = run(r#"u=; printf "<%s>" "${u:=$(echo })}""#);
    assert_eq!((out.as_str(), code), ("<}>", 0), "stderr={err}");
    let (out, err, code) = run(r#"u=; printf "<%s>" "${u:=`echo }`}""#);
    assert_eq!((out.as_str(), code), ("<}>", 0), "stderr={err}");
}

/// Task #707: the tokenizer keeps an unquoted `${ … }` region whole, so the
/// word is one token and its expansion runs — both rows are bash parity,
/// re-measured on 5.3.20. The unquoted region used to be two tokens, each
/// keeping its own literal (`<${u:=a><b}>`).
#[test]
fn colon_word_unquoted_space_is_one_word_whose_output_splits() {
    // The region is one word; its **output** field-splits, because the reference
    // is unquoted (bash `<a><b>`, not `<a b>`).
    let (out, err, code) = run(r#"u=; printf "<%s>" ${u:=a b}"#);
    assert_eq!((out.as_str(), code), ("<a><b>", 0), "stderr={err}");
    // The arity row that matters for scripts: `set -- ${u:=a b}` yields two
    // fields, the same as bash — the split spelling of the region made three.
    let (out, err, code) = run(r#"u=; set -- ${u:=a b}; printf "%s\n" "$#""#);
    assert_eq!((out.as_str(), code), ("2\n", 0), "stderr={err}");
    // The space-free spelling was already parity and stays.
    let (out, err, code) = run(r#"HOME=/h; u=; printf "<%s>" ${u:=~/x}"#);
    assert_eq!((out.as_str(), code), ("</h/x>", 0), "stderr={err}");
}
