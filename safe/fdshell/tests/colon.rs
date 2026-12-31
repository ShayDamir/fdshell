#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn colon_is_a_noop_returning_zero() {
    let (out, _err, code) = run(":; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
}

#[test]
fn colon_resets_failed_status() {
    // `:` returns 0 even after a failure (POSIX special builtin semantics):
    // the status reset is the builtin's purpose.
    let (out, _err, code) = run("false; :; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
}

#[test]
fn colon_accepts_and_discards_args() {
    let (out, _err, code) = run(": a b c; echo done");
    assert_eq!(code, 0);
    assert_eq!(out, "done\n");
}

#[test]
fn colon_accepts_expanded_arg() {
    // `:` accepts (and discards) an argument that is a param expansion. A `:-`
    // word only *supplies* a value; the `:=` arm's write is the one that persists,
    // pinned by `the_colon_idiom_persists_its_assignment` below.
    let (out, _err, code) = run(": ${x:-unset}; echo done");
    assert_eq!(code, 0);
    assert_eq!(out, "done\n");
}

#[test]
fn colon_heredoc_idiom() {
    // The heredoc body is consumed and discarded; the delimiter must be on its
    // own line, so the following statement is on the next line.
    let (out, _err, code) = run(": <<EOF\ntext\nEOF\necho after");
    assert_eq!(code, 0);
    assert_eq!(out, "after\n");
}

#[test]
fn colon_sets_last_arg() {
    let (out, _err, code) = run(": hello; echo \"$_\"");
    assert_eq!(code, 0);
    assert_eq!(out, "hello\n");
}

#[test]
fn colon_with_builtin_prefix() {
    let (out, _err, code) = run("builtin :; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
}

#[test]
fn colon_with_command_prefix() {
    let (out, _err, code) = run("command :; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
}

// --- the word-carrying family, spelled twice (task #628) ---
//
// The arms are shared with the colon forms above; the rows below are the bare
// spellings (`-` `+` `=` `?`), each measured on bash 5.3.9 and fdshell on this
// branch before pinning. The spelling decides one bit: whether a null value
// counts as unset.

/// The family's table, both spellings, one row per name state: a set value wins
/// the `-`/`?` arms and takes the word on `+`; a null value wins only where it is
/// *set* — the bare spellings — and an unset name is nothing for either spelling
/// (`printf` gets four arguments and prints the brackets itself).
#[test]
fn the_word_carrying_family_answers_both_spellings() {
    for (script, want) in [
        (
            r#"v=7; printf "[%s][%s][%s][%s]" "${v+x}" "${v-x}" "${v=q}" "${v?m}""#,
            "[x][7][7][7]",
        ),
        (
            r#"v=; printf "[%s][%s][%s][%s]" "${v+x}" "${v-x}" "${v=q}" "${v?m}""#,
            "[x][][][]",
        ),
        (
            r#"printf "[%s][%s][%s][%s]" "${u+x}" "${u-x}" "${u=q}" "${u?m}""#,
            "[][x][q][q]",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
}

/// The family is nounset-exempt because every arm carries its own word — the
/// exemption follows from the arm carrying a word, not from the spelling: with
/// `set -u` the bare arms answer bash's values at rc 0 (LESSONS "The nounset rule
/// is operator-family-dependent, the indirect rule is not").
#[test]
fn the_bare_family_is_nounset_exempt() {
    for (script, want) in [
        (
            r#"set -u; v=7; printf "[%s][%s][%s][%s]" "${v+x}" "${v-x}" "${v=q}" "${v?m}""#,
            "[x][7][7][7]",
        ),
        (r#"set -u; printf "[%s]" "${u-x}""#, "[x]"),
        (r#"set -u; printf "[%s]" "${u+x}""#, "[]"),
        (r#"set -u; printf "[%s]" "${u=q}""#, "[q]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
}

/// The `?` arm's bail, both spellings, with and without a word. bash bails the
/// script here (`-c` mode exits 127); fdshell reports its own chain and the child
/// ends at rc 1 — the documented reporting layer — and the **message** is what the
/// row pins: bash's `u: parameter not set` for the bare spelling (a null value is
/// set for it, so it can only report an unset name) against the colon arm's
/// `parameter null or not set`.
#[test]
fn the_question_arm_bails_with_its_message_spelled_twice() {
    for (script, want) in [
        (r#"printf "[%s]" "${u?}""#, "u: parameter not set"),
        (r#"printf "[%s]" "${u:?}""#, "u: parameter null or not set"),
        (r#"printf "[%s]" "${u?m}""#, "u: m"),
        (r#"set -u; printf "[%s]" "${u?m}""#, "u: m"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script:?} must bail, stderr={err:?}");
        assert_eq!(out, "", "{script:?} must print nothing");
        assert!(err.contains(want), "{script:?} stderr={err:?}");
    }
    // And a null value is *set* for the bare arm, so the same row on `v=` reports
    // nothing at rc 0 — the one bit, seen from the child.
    let (out, err, code) = run(r#"v=; printf "[%s]" "${v?}""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(err, "", "bash too");
    assert_eq!(out, "[]");
}

/// The word of a bare operator is a word (LESSONS "An operator word is a word"):
/// the pipeline runs it before the arm uses it, so a command substitution runs, a
/// tilde at its start expands, an escaped space inside quotes stays literal, and
/// an unquoted word splits and globs exactly as the colon arm's word does. Every
/// row is bash's answer; the glob row runs in a scratch dir both shells create.
#[test]
fn the_word_of_a_bare_operator_is_a_word() {
    for (script, want) in [
        (
            r#"v=7; for w in "${v+$(echo a b)}"; do printf "[%s]" "$w"; done; echo"#,
            "[a b]\n",
        ),
        (
            r#"v=7; for w in ${v+$(echo a b)}; do printf "[%s]" "$w"; done; echo"#,
            "[a][b]\n",
        ),
        (r#"v=7; printf "[%s]" "${v+a\ b}""#, "[a\\ b]"),
        (r#"v=7; [ ${v+~} = "$HOME" ] && echo same"#, "same\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
    let dir = scratch("colon-glob");
    for name in ["aa.txt", "bb.txt"] {
        std::fs::write(dir.join(name), b"").unwrap();
    }
    let output = Command::new(BIN)
        .current_dir(&*dir)
        .args([
            "-c",
            r#"v=7; for w in ${v+*.txt}; do printf "[%s]" "$w"; done; echo"#,
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(output.status.code().unwrap_or(-1), 0);
    assert_eq!(str::from_utf8(&output.stderr).unwrap(), "");
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap(),
        "[aa.txt][bb.txt]\n"
    );
}

/// Names that are not names: bash reads the operator byte inside them (task #166
/// owns the name rule), and fdshell now reads the same operator — `${a+b}` is the
/// `+` arm on the unset name `a` (nothing), and `${my-var}` the `-` arm on the
/// unset name `my` with the word `var`. bash measures `[var]` and `[]`; the
/// assignment in front of each row is what differs between the shells (bash
/// rejects those names as assignments, fdshell takes `myvar=`/`ab=`), so both
/// rows are pinned through names that are names everywhere.
#[test]
fn the_operator_reading_wins_over_a_name_that_is_not_one() {
    for (script, want) in [
        (r#"ab=hi; printf "[%s]" "${a+b}""#, "[]"),
        (r#"myvar=hi; printf "[%s]" "${my-var}""#, "[var]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
}

/// The colon byte at index 0 opens no arm: with no name in front of it the scan
/// moves on, and one byte later the arm byte fires as a **bare** arm on the
/// degenerate name `:` (pinned at scan level in
/// `src/substitute/tests.rs::pattern_operator_scan_is_positional`). Measured on
/// bash 5.3.20 and fdshell on this branch before pinning: bash rejects all four
/// spellings (`bad substitution`, rc 1), fdshell answers the unset name `:` — the
/// same shape as the pinned `${^x}` (case family) and `${:1}` (substring family).
/// The rows are also the end-to-end kill of `split_operator`'s index-0 guard:
/// under `i >= 0` the empty scan name falls through `brace.rs`'s degenerate guard
/// and every row answers `[]` (measured).
#[test]
fn the_colon_at_index_zero_opens_no_arm() {
    for (script, want) in [
        (r#"printf "[%s]" "${:-y}""#, "[y]"),
        (r#"printf "[%s]" "${:+y}""#, "[]"),
        (r#"printf "[%s]" "${:=y}""#, "[y]"),
        (r#": "${:=y}"; printf "[%s]" "${:}""#, "[y]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
    // The `?` arm bails on the degenerate name, as the family bails on an unset
    // one: rc 1 and fdshell's own `: y` message, where bash reports the name.
    let (out, err, code) = run(r#"printf "[%s]" "${:?y}""#);
    assert_eq!(code, 1, "stderr={err:?}");
    assert_eq!(out, "", "must print nothing");
    assert!(err.contains(": y"), "stderr={err:?}");
}

/// The `:=` arm writes, and the write survives the command that made it — which
/// for `:` means it survives a *fork*: `:` is intercepted in the parent, its words
/// are expanded there, and the value the arm computed is committed to the parent's
/// state (task #153). Every row is bash 5.3.9's answer, measured on both shells
/// before pinning. The last row is the control: no arm, no write.
#[test]
fn the_colon_idiom_persists_its_assignment() {
    for (script, want) in [
        (r#": "${x:=d}"; printf "[%s]" "$x""#, "[d]"),
        (r#": ${x:=d}; printf "[%s]" "${x-unset}""#, "[d]"),
        (
            r#": "${x:=d}"; : "${y:=e}"; printf "[%s][%s]" "$x" "$y""#,
            "[d][e]",
        ),
        (
            r#": "${x:=d}"; printf "[%s]" "$x"; printf "[%s]" "$x""#,
            "[d][d]",
        ),
        (r#"set -u; : "${x:=d}"; printf "[%s]" "$x""#, "[d]"),
        (r#"x=hi; :; printf "[%s]" "$x""#, "[hi]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
}

/// Expansion is left to right, so a word *before* the arm sees the name as it was
/// and the arm's write lands after it — the row bash measures as `[unset] d`. This
/// is the same command, so no report-back is involved: the write happens in the
/// parent's own state as the words are expanded.
#[test]
fn a_word_before_the_colon_assignment_sees_the_old_value() {
    let (out, err, code) = run(r#"unset x; echo "[${x-unset}]" "${x:=d}""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(err, "", "bash too");
    assert_eq!(out, "[unset] d\n");
}

/// `$_` is the last argument of the command, and `:`'s arguments are the *expanded*
/// words — so an arm that produces a value puts that value in `$_`, while an arm
/// that produces nothing leaves `$_` at `:`'s own name. Rows measured on bash 5.3.9.
#[test]
fn colon_sets_last_arg_from_the_expanded_word() {
    for (script, want) in [
        (r#": ${q:=d}; echo "[$_]""#, "[d]\n"),
        (r#": ${q:-s}; echo "[$_]""#, "[s]\n"),
        (r#": ${q:+s}; echo "[$_]""#, "[:]\n"),
        (r#"x=7; : ${q:+s}; echo "[$_]""#, "[:]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
}

/// The `:=` word is the parameter's **one scalar text**, so its `$@` space-joins
/// whatever `IFS` is (`Join::Assign`), while `$*` joins on the first `IFS` byte.
/// Rows measured on bash 5.3.20; they are what keeps the arm's join policy on
/// `substitute/param_op/policy.rs::join_of` honest.
#[test]
fn the_assign_word_joins_the_positionals_into_one_text() {
    for (script, want) in [
        (
            r#"set -- a b; IFS=,; v=; echo "${v:=$@}"; echo "[$v]""#,
            "a b\n[a b]\n",
        ),
        (
            r#"set -- a b; IFS=,; v=; echo "${v:=$*}"; echo "[$v]""#,
            "a,b\n[a,b]\n",
        ),
        (
            r#"set -- a b; v=; echo "${v:=$@}"; echo "[$v]""#,
            "a b\n[a b]\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
}

/// Task #905: a lone `${u=hello}` as word 0 is a command word, not an
/// assignment prefix — the parse-time `NAME=value` classification must
/// reject the `${u` lhs, so the word expands through the ordinary
/// pipeline, assigns `u` and then looks up `hello` (bash: `hello: command
/// not found`, rc 127; fdshell's not-found rc is 1).
#[test]
fn a_lone_braced_assign_as_word_zero_assigns_then_looks_up_the_value() {
    let (out, err, code) = run(r#"${u=hello}; echo "u=$u rc=$?""#);
    assert_eq!(code, 0, "the follow-up echo succeeds, stderr={err:?}");
    assert!(err.contains("hello"), "stderr={err:?}");
    assert_eq!(out, "u=hello rc=1\n");
    // With a following word the value is the command and the word is its
    // argument: the assignment still lands before the lookup.
    let (out, err, code) = run(r#"${u=echo} hi; echo "u=$u""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\nu=echo\n");
}
