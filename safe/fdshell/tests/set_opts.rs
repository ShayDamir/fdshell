#![allow(clippy::unwrap_used)]

use std::process::{Command, Stdio};
use std::str;
use testutil::Scratch;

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

/// Run with the child's cwd set to `cwd` (for the noglob scratch dir).
fn run_in(cwd: &str, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .current_dir(cwd)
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

fn scratch() -> (String, Scratch) {
    let guard = testutil::scratch("setopts");
    for name in ["a1", "a2"] {
        std::fs::write(guard.join(name), name.as_bytes()).unwrap();
    }
    (guard.to_str().unwrap().to_string(), guard)
}

// --- -e / +e (errexit) ---

#[test]
fn errexit_stops_the_shell_on_failing_command() {
    let (out, _err, code) = run("set -e; false; echo after");
    assert_eq!(code, 1);
    assert!(!out.contains("after"), "stdout={out:?}");
}

#[test]
fn errexit_off_again_runs_the_rest() {
    let (out, _err, code) = run("set -e; set +e; false; echo after");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "after\n");
}

#[test]
fn errexit_and_list_failure_is_exempt() {
    // `false` is not the command following the final `&&`: exempt (bash).
    let (out, _err, code) = run("set -e; false && echo x; echo after");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "after\n");
}

#[test]
fn errexit_final_and_command_fires() {
    let (out, _err, code) = run("set -e; true && false; echo after");
    assert_eq!(code, 1);
    assert!(!out.contains("after"), "stdout={out:?}");
}

#[test]
fn errexit_if_condition_is_exempt() {
    let (out, _err, code) = run("set -e; if false; then echo y; fi; echo after");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "after\n");
}

#[test]
fn errexit_while_condition_is_exempt() {
    let (out, _err, code) = run("set -e; while false; do echo y; done; echo after");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "after\n");
}

#[test]
fn errexit_loop_body_fires() {
    let (out, _err, code) = run("set -e; for x in a b; do false; done; echo after");
    assert_eq!(code, 1);
    assert!(!out.contains("after"), "stdout={out:?}");
}

#[test]
fn errexit_uses_pipeline_last_status() {
    let (out, _err, code) = run("set -e; true | false; echo after");
    assert_eq!(code, 1);
    assert!(!out.contains("after"), "stdout={out:?}");
    let (out, _err, code) = run("set -e; false | true; echo after");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "after\n");
}

#[test]
fn errexit_function_body_fires() {
    let (out, _err, code) = run("set -e; f() { false; }; f; echo after");
    assert_eq!(code, 1);
    assert!(!out.contains("after"), "stdout={out:?}");
}

// --- -u / +u (nounset) ---

#[test]
fn nounset_unbound_var_fails() {
    let (_out, err, code) = run("set -u; echo $x");
    assert_eq!(code, 1);
    assert!(err.contains("x: unbound variable"), "stderr={err:?}");
}

#[test]
fn nounset_bound_var_is_fine() {
    let (out, _err, code) = run("set -u; X=1; echo $X");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "1\n");
}

#[test]
fn nounset_off_expands_empty() {
    // `set +u` restores the POSIX rule: an unset parameter expands to empty.
    let (out, _err, code) = run("set -u; set +u; echo $x");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "\n");
}

#[test]
fn nounset_out_of_range_positional_fails() {
    let (_out, err, code) = run("set -u; echo $1");
    assert_eq!(code, 1);
    assert!(err.contains("1: unbound variable"), "stderr={err:?}");
}

#[test]
fn nounset_arith_read_bails() {
    // The arithmetic lookup obeys `set -u` too (task #170), and the
    // failure is fatal (task #798): the forked child's report ends the run
    // at rc 1 with no tail; bash 5.3.20 prints the same report and its `-c`
    // exits 127 (the accepted `-c` quirk, LESSONS).
    let (out, err, code) = run("set -u; echo $((unsetv+1)); echo after");
    assert!(err.contains("unsetv: unbound variable"), "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(code, 1, "out={out:?}");
}

// --- -f / +f (noglob) ---

#[test]
fn noglob_keeps_star_literal() {
    let (out, _err, code) = run("set -f; echo *");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "*\n");
}

#[test]
fn noglob_off_expands_again() {
    let (dir, _scratch) = scratch();
    let (out, _err, code) = run_in(&dir, "set -f; set +f; echo a*");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "a1 a2\n");
}

#[test]
fn noglob_on_keeps_matching_pattern_literal() {
    let (dir, _scratch) = scratch();
    let (out, _err, code) = run_in(&dir, "set -f; echo a*");
    assert_eq!(code, 0, "out={out:?}");
    assert_eq!(out, "a*\n");
}

// --- -v / +v (verbose) ---

#[test]
fn verbose_echoes_statements_to_stderr() {
    let (out, err, code) = run("set -v; echo hi");
    assert_eq!(code, 0);
    assert_eq!(out, "hi\n");
    assert!(err.contains("echo hi"), "stderr={err:?}");
}

#[test]
fn verbose_off_again_stops_echoing() {
    let (_out, err, code) = run("set -v; builtin echo hi; set +v; builtin echo bye");
    assert_eq!(code, 0);
    assert!(err.contains("builtin echo hi"), "stderr={err:?}");
    assert!(!err.contains("builtin echo bye"), "stderr={err:?}");
}

// --- concatenated short flags (`set -eu`, `set +ef`) ---

#[test]
fn cluster_sets_every_flag_in_the_word() {
    let (out, _err, code) = run("set -eu; echo $-");
    assert_eq!(code, 0, "stderr={_err:?}");
    assert_eq!(out, "eu\n");
}

#[test]
fn cluster_duplicate_flag_is_idempotent() {
    let (out, _err, code) = run("set -ee; echo $-");
    assert_eq!(code, 0, "stderr={_err:?}");
    assert_eq!(out, "e\n");
}

#[test]
fn cluster_nounset_flag_bails_unbound() {
    let (_out, err, code) = run("set -eu; echo $x");
    assert_eq!(code, 1);
    assert!(err.contains("x: unbound variable"), "stderr={err:?}");
}

#[test]
fn cluster_errexit_flag_stops_the_shell() {
    let (out, _err, code) = run("set -eu; false; echo after");
    assert_eq!(code, 1);
    assert!(!out.contains("after"), "stdout={out:?}");
}

#[test]
fn cluster_clears_every_named_flag() {
    let (dir, _scratch) = scratch();
    // `-f` alone keeps the pattern literal; `+ef` clears noglob (and errexit).
    let (out, _err, code) = run_in(&dir, "set -f; set +ef; echo a*");
    assert_eq!(code, 0, "stderr={_err:?}");
    assert_eq!(out, "a1 a2\n");
}

#[test]
fn cluster_leaves_the_flags_it_does_not_name() {
    let (dir, _scratch) = scratch();
    let (out, _err, code) = run_in(&dir, "set -f; set +e; echo a*");
    assert_eq!(code, 0, "stderr={_err:?}");
    assert_eq!(out, "a*\n", "`f` is untouched by `set +e`");
}

#[test]
fn cluster_verbose_flag_echoes_statements() {
    let (out, err, code) = run("set -uv; builtin echo hi; set +v; builtin echo bye");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\nbye\n");
    assert!(err.contains("builtin echo hi"), "stderr={err:?}");
    assert!(!err.contains("builtin echo bye"), "stderr={err:?}");
}

#[test]
fn cluster_that_turns_on_xtrace_is_not_itself_traced() {
    // bash parity: `set -xf` traces `echo hi`, not the `set` that enabled xtrace.
    let (out, err, code) = run("set -xf; echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    assert!(err.contains("+ echo hi"), "stderr={err:?}");
    assert!(!err.contains("+ set -xf"), "stderr={err:?}");
}

#[test]
fn cluster_is_traced_when_xtrace_is_already_on() {
    let (out, err, code) = run("set -x; set -eu; echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    assert!(err.contains("+ set -eu"), "stderr={err:?}");
}

#[test]
fn cluster_unknown_flag_is_a_builtin_error() {
    let (_out, err, code) = run("set -ez");
    assert_eq!(code, 1);
    assert!(err.contains("set") && err.contains("-ez"), "stderr={err:?}");

    // fdshell converts the report (task #771) and runs the rest; bash reports
    // status 2 and runs the rest too — the rc value is the conversion rule's.
    let (out, err, code) = run("set -ez; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("after"), "stdout={out:?}");
}

#[test]
fn cluster_mid_cluster_sign_is_an_unknown_flag() {
    let (_out, err, code) = run("set -e+u; echo after");
    assert_eq!(code, 0);
    assert!(err.contains("-e+u"), "stderr={err:?}");
}

#[test]
fn cluster_names_the_whole_word_not_the_offending_byte() {
    // bash names the first unknown byte (`set: -c: invalid option`); fdshell
    // names the word (accepted divergence, README).
    let (_out, err, code) = run("set -abc");
    assert_eq!(code, 1);
    assert!(err.contains("-abc"), "stderr={err:?}");
}

#[test]
fn cluster_error_reports_before_the_builtin_keyword_check() {
    let (_out, err, code) = run("builtin set -e");
    assert_eq!(code, 1);
    assert!(err.contains("prefix is not supported"), "stderr={err:?}");
    let (_out, err, code) = run("builtin set -z");
    assert_eq!(code, 1);
    assert!(err.contains("-z"), "stderr={err:?}");
}

/// Every word of a `set` line is an option word until a signless word or `--`
/// ends option parsing (bash 5.3.20, measured 2026-12-11: `set -eu -f` applies
/// all three). fdshell prints `$-` in its own table order.
#[test]
fn multi_word_flag_lists_apply_every_word() {
    let (out, err, code) = run("set -eu -f; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[euf]\n");
    // A clearing sign behind a setting one clears only the bytes it names.
    let (out, err, code) = run("set -eu -f; set -eu +f; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[eu]\n");
}

/// The words behind the option words are the positional parameters (POSIX 2.15,
/// bash 5.3.20: `set -eu foo bar` → `$#`=2, `$1`=foo).
#[test]
fn operands_after_flags_rebind_the_positional_parameters() {
    let (out, err, code) = run("set -eu foo bar; builtin echo $# $1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "2 foo\n");
    // A sign-shaped word behind an operand is an operand, not a flag.
    let (out, err, code) = run("set -e foo -x; builtin echo $# $1 $2");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "2 foo -x\n");
    // `--` ends option parsing and skips its own word.
    let (out, err, code) = run("set -e -- foo; builtin echo $# $1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1 foo\n");
    // A bare `set --` clears the positionals.
    let (out, err, code) = run("set -- a; set -e --; builtin echo $#");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "0\n");
}

/// A signless word is an operand, every word behind it stays one, and the
/// operands run the same expansion pipeline `set --` has always used.
#[test]
fn bare_words_are_operands() {
    let (out, err, code) = run("set foo bar; builtin echo $# $1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "2 foo\n");
    let (out, err, code) = run("X=hello; set -e $X; builtin echo $# $1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1 hello\n");
    let (out, err, code) = run("X='a b'; set -e $X; builtin echo $# $1 $2");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "2 a b\n");
}

/// `-o` is valid inside a cluster: the byte consumes the word behind it as the
/// option name (bash 5.3.20: `set -eo pipefail` is rc 0). A sign-shaped or
/// empty word is not a name — the option list prints and the walk continues.
#[test]
fn dash_o_works_inside_a_cluster() {
    let (out, err, code) = run("set -eo errexit; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[e]\n");
    let (out, err, code) = run("set -euo nounset; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[eu]\n");
    // `set -o -e`: the list prints, then `-e` is applied (bash measures the same).
    let (out, err, code) = run("set -o -e; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.ends_with("[e]\n"), "stdout={out:?}");
    assert!(out.contains("errexit off"), "stdout={out:?}");
    // `set -eo` with no name word lists the options, `-e` already applied
    // (bash 5.3.20 prints `errexit on` there too).
    let (out, err, code) = run("set -eo; builtin echo rc=$?");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("rc=0"), "stdout={out:?}");
    assert!(out.contains("errexit on"), "stdout={out:?}");
    // An empty word is not a name either: the list prints and it is an operand.
    let (out, err, code) = run(r#"set -o ""; builtin echo $# "$1""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.ends_with("1 \n"), "stdout={out:?}");
}

/// `set -` and `set +` are accepted at rc 0 (they used to fall through to
/// external lookup). `-` clears xtrace and verbose as bash does (measured
/// 5.3.20: `set -x; set -` → `[$-]` `[hBc]`); `+` changes nothing.
#[test]
fn lone_sign_forms_are_accepted() {
    let (out, err, code) = run("set -; builtin echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n");
    assert!(!err.contains("resolve command path"), "stderr={err:?}");
    let (out, err, code) = run("set +; builtin echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n");
    assert!(!err.contains("resolve command path"), "stderr={err:?}");
    let (out, err, code) = run("set -x; set -; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n", "`-` cleared xtrace");
    let (out, err, code) = run("set -x; set +; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[x]\n", "`+` changed nothing");
    let (out, err, code) = run("set -v; set -; builtin echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    assert!(
        !err.contains("builtin echo hi"),
        "`-` cleared verbosity too: stderr={err:?}"
    );
    // `-` ends option parsing: the words behind it are operands.
    let (out, err, code) = run("set - -e foo; builtin echo $# $1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "2 -e\n");
}

// --- -C / +C (noclobber) and -i / +i (ignoreeof): the table's short flags ---

/// `set -C` is `set -o noclobber`: the short flag was advertised by the option
/// table but the cluster parser did not accept it (task #231).
#[test]
fn short_noclobber_flag_blocks_overwrite() {
    let (dir, _scratch) = scratch();
    // `scratch()` writes `a1`/`a2`, so `a1` is an existing target.
    let (out, err, code) = run_in(&dir, "set -C; builtin echo q > a1");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("noclobber"), "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(&dir).join("a1")).unwrap(),
        "a1",
        "the blocked write leaves the target untouched"
    );
}

#[test]
fn short_noclobber_flag_restores_overwrite_when_cleared() {
    let (dir, _scratch) = scratch();
    let (out, err, code) = run_in(&dir, "set -C; set +C; builtin echo q > a1; cat a1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "q\n", "stdout={out:?}");
}

#[test]
fn short_noclobber_flag_shows_in_dollar_dash_and_clusters() {
    // `$-` prints the table's flags in table order (noclobber is its first entry).
    let (out, err, code) = run("set -C; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[C]\n", "stdout={out:?}");
    // bash: `set -Ce` → `[ehBCc]`; fdshell prints its own bytes, same flags set.
    let (out, err, code) = run("set -Ce; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[Ce]\n", "stdout={out:?}");
    let (out, err, code) = run("set -Ce; set +Ce; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n", "stdout={out:?}");
    // `>|` is still the bypass under the short flag (bash: rc 0, target truncated).
    let (dir, _scratch) = scratch();
    let (out, err, code) = run_in(&dir, "set -C; builtin echo q >| a1; cat a1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "q\n", "stdout={out:?}");
}

#[test]
fn short_noclobber_flag_is_the_same_option_as_dash_o_noclobber() {
    let (out, err, code) = run("set -C; shopt -q noclobber; builtin echo $?");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "0\n", "stdout={out:?}");
    let (out, err, code) = run("set -C; set +C; shopt -q noclobber; builtin echo $?");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "1\n", "stdout={out:?}");
    let (out, err, code) = run("set -C; set -o");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("noclobber on"), "stdout={out:?}");
}

/// The byte match is exact: `-C` is noclobber, `-c` is not in the table (bash
/// rejects it too), and an unknown byte next to a known one is still the error —
/// reported and converted (task #771), so the run continues.
#[test]
fn short_flag_bytes_are_case_sensitive() {
    for word in ["-c", "-Cvz", "-aC"] {
        let (out, err, code) = run(&format!("set {word}; builtin echo after"));
        assert_eq!(code, 0, "`set {word}` must fail: stdout={out:?}");
        assert!(err.contains(word), "stderr={err:?}");
        assert!(
            out.contains("after"),
            "the converted report lets the run continue"
        );
    }
}

#[test]
fn short_ignoreeof_flag_shows_in_dollar_dash_and_shopt() {
    // fdshell gives `-i` its own meaning (`ignoreeof`); non-interactive bash
    // rejects it as an invalid option (accepted divergence, README).
    let (out, err, code) = run("set -i; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[i]\n", "stdout={out:?}");
    let (out, err, code) = run("set -i; set +i; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n", "stdout={out:?}");
    let (out, err, code) = run("set -i; shopt -q ignoreeof; builtin echo $?");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "0\n", "stdout={out:?}");
}

// --- -m / +m / -o monitor: the monitor bit (task #684) ---

/// Measured on bash 5.3.20 on this host, 2026-12-02: a non-interactive `bash -c`
/// `$-` has no `m`, and `set -m` puts the byte there at rc 0; `set -o monitor` is
/// the same bit and lands the same byte here, because fdshell reads one table for
/// all spellings. `set +m` on a fresh shell clears nothing and ends rc 0.
#[test]
fn short_monitor_flag_shows_in_dollar_dash() {
    let (out, err, code) = run("set -m; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[m]\n", "stdout={out:?}");
    let (out, err, code) = run("set +m; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n", "stdout={out:?}");
    let (out, err, code) = run("set -o monitor; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[m]\n", "stdout={out:?}");
    let (out, err, code) = run("set -m; set +m; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n", "stdout={out:?}");
}

/// The one table answers all three spellings; the byte order stays fdshell's table
/// order (bash's `$-` is its own fixed table — measured `efhmuvxBCc` for
/// `set -m -e -u -x -C -f -v`, pinned single-flag elsewhere).
#[test]
fn monitor_is_the_same_option_as_dash_o_monitor() {
    let (out, err, code) = run("set -m; set -o");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("monitor on"), "stdout={out:?}");
    let (out, err, code) = run("set -em; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[em]\n", "stdout={out:?}");
    let (out, err, code) = run("set -me; builtin echo [$-]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[em]\n", "stdout={out:?}");
}

// --- `-o posix`: the option and the abort scope it gates (task #631) ---

/// Measured on bash 5.3.20 on this host, 2026-12-14: `set -o posix` answers
/// `posix on` at rc 0, `set +o posix` turns it back off, and `set -o posix; echo $-`
/// still answers `hBc` — the option carries **no byte** in `$-` (fdshell's
/// non-interactive `$-` is empty either way). The abort rule the bit gates is
/// pinned in `redirect.rs`; here is the option's own surface.
#[test]
fn posix_is_accepted_listed_and_reversible() {
    let (out, err, code) = run("set -o posix; builtin echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -o posix; set -o");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("posix on"), "stdout={out:?}");
    let (out, err, code) = run("set -o posix; set -o | grep posix");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("posix on"), "stdout={out:?}");
    let (out, err, code) = run("set -o posix; set +o posix; set -o | grep posix");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("posix off"), "stdout={out:?}");
    // `$-` gains no byte: the option has no short flag in the table.
    let (out, err, code) = run("builtin echo [$-]; set -o posix; builtin echo [$-]");
    assert_eq!((out.as_str(), code), ("[]\n[]\n", 0), "stderr={err:?}");
}

/// fdshell has **one** option table, so `shopt -s posix` answers where bash
/// rejects it (`shopt: posix: invalid shell option name`, rc 1) — the
/// `monitor`/`checkwinsize` precedent, POSIX_COMPATIBILITY.md's divergence.
#[test]
fn posix_answers_through_the_one_table() {
    let (out, err, code) = run("shopt -s posix; shopt -q posix; builtin echo $?");
    assert_eq!((out.as_str(), code), ("0\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -o posix; shopt -q posix; builtin echo $?");
    assert_eq!((out.as_str(), code), ("0\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -o posix; set +o posix; shopt -q posix; builtin echo $?");
    assert_eq!((out.as_str(), code), ("1\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set +o posix; shopt -q posix; builtin echo $?");
    assert_eq!((out.as_str(), code), ("1\n", 0), "stderr={err:?}");
}

// --- `$-` and free integration ---

#[test]
fn dash_shows_active_short_flags() {
    let (out, _err, code) = run("echo $-");
    assert_eq!(code, 0);
    assert_eq!(out, "\n");
    let (out, _err, code) = run("set -e; echo $-");
    assert_eq!(code, 0);
    assert_eq!(out, "e\n");
    let (out, _err, code) = run("set -u; set -f; set -v; echo $-");
    assert_eq!(code, 0);
    assert_eq!(out, "ufv\n");
}

#[test]
fn posix_flags_settable_via_set_dash_o() {
    let (out, _err, code) = run("set -o errexit; false; echo after");
    assert_eq!(code, 1);
    assert!(!out.contains("after"), "stdout={out:?}");
    let (_out, err, code) = run("set -o nounset; echo $x");
    assert_eq!(code, 1);
    assert!(err.contains("x: unbound variable"), "stderr={err:?}");
    let (out, _err, code) = run("set -o noglob; echo *");
    assert_eq!(code, 0);
    assert_eq!(out, "*\n");
    let (out, _err, code) = run("set -o verbose; echo hi");
    assert_eq!(code, 0);
    assert_eq!(out, "hi\n");
}

#[test]
fn posix_flags_visible_to_shopt() {
    let (out, _err, code) = run("set -f; shopt -q noglob; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
    let (out, _err, code) = run("shopt -q noglob; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "1\n");
}

#[test]
fn xtrace_covers_short_flag_set() {
    let (_out, err, code) = run("set -x; set -e; set +x");
    assert_eq!(code, 0);
    assert!(err.contains("+ set -e"), "stderr={err:?}");
}

/// `set -u` bails an unbound variable in a `for … in` list too (task #131
/// runs the argument pipeline there): rc 1, `unbound variable`, no iteration.
/// bash's `-c` mode exits 127 (docs/lessons/ accepts the rc asymmetry).
#[test]
fn for_list_nounset_bails() {
    let (out, err, code) = run("set -u; for w in $undef; do echo hit; done; echo after");
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("undef: unbound variable"), "stderr={err:?}");
    assert_eq!(out, "");
}

/// `set -v` on a joined list (task #492, POSIX #2.9): the verbose trace is of the
/// physical lines as they are read, and only the commands that run produce output.
/// Measured 2026-10-30 against bash 5.3.9 (whose rc each row shows) and this build.
#[test]
fn verbose_trace_of_a_joined_cond_list() {
    for (script, want, rc) in [
        ("set -v; false &&\necho b", "", 1),
        ("set -v; true ||\necho b", "", 0),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
        for line in ["false &&", "true ||", "echo b"] {
            if script.contains(line) {
                assert!(
                    err.contains(line),
                    "{script}: the line read is traced: {err}"
                );
            }
        }
    }
}

/// Task #578: `set -o`'s option listing propagates a failing write at rc 1
/// through `CmdError::ListingWriteFailed` — bash's `set: write error: No space
/// left on device` at rc 1, and the `hash`/`jobs` precedent for a destination the
/// user can act on (§4.7). The option list is never empty, the failing statement
/// is **last** (the task #179 family), and the row pins text and rc, never an
/// `at …` frame (debug builds add them).
#[test]
fn set_option_listing_write_failure_is_reported() {
    let (out, err, code) = run("set -o > /dev/full");
    assert_eq!(
        code, 1,
        "the write failure is reported, not dropped: stderr={err:?}"
    );
    assert!(out.is_empty(), "nothing reaches stdout: {out:?}");
    assert!(
        err.contains("set: failed to write to standard output"),
        "the variant's own text: {err:?}"
    );
}

/// A nounset failure is fatal in `-c` mode (task #798): the report ends the
/// run at rc 1 with no tail, for a word, an assignment and a function body.
#[test]
fn nounset_failure_is_fatal() {
    for script in [
        r#"set -u; echo "$undef"; echo after"#,
        r#"set -u; x=$undef; echo after"#,
        r#"set -u; f() { echo $undef; }; f; echo after"#,
        r#"set -u; echo ${undef:?m}; echo after"#,
        r#"set -u; echo $undef && echo after"#,
        r#"set -u; x=$undef echo hi; echo after"#,
        r#"set -u; $undef; echo after"#,
        r#"set -u; echo hi > $undef; echo after"#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "{script}: {err:?} {out:?}");
        assert_eq!(out, "", "{script}: {out:?}");
        assert!(
            err.contains("unbound variable") || err.contains("undef: m"),
            "{script}: {err:?}"
        );
    }
}

/// A fatal expansion inside a pipeline stage or a subshell dies with the
/// child; the parent continues (task #798, bash-measured).
#[test]
fn nounset_failure_in_a_stage_or_subshell_dies_with_the_child() {
    let (out, err, code) = run("set -u; echo $undef | cat; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n");
    assert!(err.contains("unbound variable"), "stderr={err:?}");

    let (out, err, code) = run("( set -u; echo $undef; echo inner ); echo outer");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "outer\n");
    assert!(err.contains("unbound variable"), "stderr={err:?}");
}

/// A fatal expansion in a background job dies with the child: the parent
/// continues and the report prints exactly once (task #798).
#[test]
fn nounset_failure_in_a_background_job_dies_with_the_child() {
    let (out, err, code) = run("set -u; echo $undef & wait; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n");
    assert_eq!(
        err.matches("unbound variable").count(),
        1,
        "the fatal frame must not print a second time: {err:?}"
    );
    assert!(
        !err.contains("already reported once"),
        "the fatal frame must not print a second time: {err:?}"
    );
}

/// A fatal expansion in a backgrounded cond list dies with the child too
/// (task #798): the list child runs the same fatal guard, so the parent
/// continues and the report prints exactly once.
#[test]
fn nounset_failure_in_a_background_list_dies_with_the_child() {
    for script in [
        "set -u; echo $undef && echo after & wait; echo after",
        "set -u; echo $undef || echo after & wait; echo after",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err:?}");
        assert_eq!(out, "after\n", "{script}");
        assert_eq!(
            err.matches("unbound variable").count(),
            1,
            "{script}: the fatal frame must not print a second time: {err:?}"
        );
        assert!(
            !err.contains("already reported once"),
            "{script}: the fatal frame must not print a second time: {err:?}"
        );
    }
}

/// In script-file mode a fatal expansion prints the report once and exits
/// 1, with no tail (task #798).
#[test]
fn nounset_failure_in_a_script_file_prints_once_and_exits_one() {
    let dir = testutil::scratch("setopts-fatal");
    let path = dir.join("fatal.sh");
    std::fs::write(&path, "set -u\necho $undef\necho after\n").unwrap();
    let output = std::process::Command::new(BIN)
        .arg(&path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), "");
    let err = str::from_utf8(&output.stderr).unwrap();
    assert_eq!(err.matches("unbound variable").count(), 1, "stderr={err:?}");
    assert!(!err.contains("already reported once"), "stderr={err:?}");
}

/// A nounset failure in a redirect target is fatal for a forked builtin
/// but dies with the child for an external command (task #798).
#[test]
fn nounset_failure_in_a_redirect_target_depends_on_the_command() {
    let (out, err, code) = run("set -u; echo hi > $undef; echo after");
    assert_eq!(code, 1, "stderr={err:?}");
    assert_eq!(out, "");
    assert!(err.contains("unbound variable"), "stderr={err:?}");
    let (out, err, code) = run("set -u; cat < $undef; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n");
}
