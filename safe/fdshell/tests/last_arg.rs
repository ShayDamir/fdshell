#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    run_env(script, &[])
}

/// The same run with extra environment entries — rows whose script lands on
/// `$HOME` need one (the hermetic test sandbox has no home to land on).
fn run_env(script: &str, env: &[(&str, &std::path::Path)]) -> (String, String, i32) {
    let mut cmd = Command::new(BIN);
    cmd.args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (key, value) in env {
        cmd.env(key, value);
    }
    let output = cmd.output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn last_arg_of_previous_command() {
    let (out, err, code) = run("true a b; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "b\n");
}

#[test]
fn last_arg_is_expanded() {
    let (out, err, code) = run("x=hello; true $x; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hello\n");
}

#[test]
fn no_args_falls_back_to_command_name() {
    let (out, err, code) = run("true; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "true\n");
}

#[test]
fn quoted_last_arg_stays_one_word() {
    let (out, err, code) = run("true \"last quoted\"; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "last quoted\n");
}

#[test]
fn command_substitution_arg_is_expanded() {
    let (out, err, code) = run("true $(builtin echo sub); builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "sub\n");
}

#[test]
fn failed_command_still_sets_last_arg() {
    let (out, _err, _code) = run("nonexistent_cmd_xyz arg; builtin echo $_");
    assert_eq!(out, "arg\n");
}

#[test]
fn pipeline_does_not_update_last_arg() {
    let (out, err, code) =
        run("builtin echo prev >/dev/null; builtin echo a | grep a; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a\n[prev]\n");
}

#[test]
fn background_does_not_update_last_arg() {
    let (out, err, code) = run("builtin echo prev >/dev/null; true a b &>&bg; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[prev]\n");
}

#[test]
fn plain_assignment_clears_last_arg() {
    let (out, err, code) = run("true a; x=1; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n");
}

#[test]
fn the_omitted_command_name_clears_last_arg() {
    // bash 5.3.9 (measured 2026-11-05) sets `$_` to the **empty command name** for
    // the omitted-name command — the same rule as the assignment above. Both spellings
    // of the arm clear it: the parse-built redirect-only statement (`>g`, task #303)
    // and the word that expanded to no word (`$(true) >g`, task #426). The file lands
    // in a scratch dir.
    let dir = scratch("last-arg-omitted_name");
    for script in [
        "true a; >g; builtin echo [$_]",
        "true a; $(true) >g; builtin echo [$_]",
    ] {
        let (out, err, code) = run(&format!("cd {}; {}", dir.display(), script));
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, "[]\n", "{script}");
        assert_eq!(err, "", "{script}: bash is silent");
        std::fs::remove_file(dir.join("g")).ok();
    }
}

#[test]
fn for_loop_inner_commands_update_last_arg() {
    // Like bash, the loop body's last command sets `$_` (no clear at loop end).
    let (out, err, code) = run("for i in 1 2; do true p q; done; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[q]\n");
}

#[test]
fn eval_keeps_its_own_last_arg() {
    let (out, err, code) = run("eval \"builtin echo b c\"; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "b c\n[builtin echo b c]\n");
}

#[test]
fn set_positional_updates_last_arg_expanded() {
    let (out, err, code) = run("a=zeta; set -- $a omega; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "omega\n");
}

/// Every operand form of `set` reports its expanded words (task #249), so `$_`
/// is the last **expanded** word — bash 5.3.20 measures the same. A form with no
/// operands keeps the raw rule: `$_` is the last word it consumed (`-`, `+`).
#[test]
fn set_operand_forms_update_last_arg_expanded() {
    for (script, want) in [
        (
            "a=zeta; set -e $a omega; builtin echo \"[$_]\"",
            "[omega]\n",
        ),
        ("set -eu foo bar; builtin echo \"[$_]\"", "[bar]\n"),
        ("set foo bar; builtin echo \"[$_]\"", "[bar]\n"),
        ("set -e foo -x; builtin echo \"[$_]\"", "[-x]\n"),
        ("set -; builtin echo \"[$_]\"", "[-]\n"),
        ("set +; builtin echo \"[$_]\"", "[+]\n"),
        ("set -e; builtin echo \"[$_]\"", "[-e]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, want, "{script}");
    }
}

#[test]
fn intercept_without_args_falls_back_to_command_name() {
    let (out, err, code) = run("cd /tmp; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "/tmp\n");
}

#[test]
fn unset_updates_last_arg() {
    let (out, err, code) =
        run("builtin openat2 --flags O_RDONLY /dev/null %>%f; unset %f; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "f\n");
}

#[test]
fn braced_and_split_forms() {
    let (out, err, code) = run("true a b; x=${_}; builtin echo $x");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "b\n");
}

fn run_without_env_underscore(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .env_remove("_")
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
fn last_arg_empty_when_never_set() {
    // Inherited `_` is removed: an unset parameter expands to empty, so `$_`
    // prints nothing (the same rule as every other parameter).
    let (out, err, code) = run_without_env_underscore("builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n");
}

#[test]
fn dollar_underscore_longer_name_stays_variable() {
    // `$_y` is the variable `_y`, not the special `$_` followed by `y`. The
    // name is bound so the longest-match probe is observable (an unset name
    // expands to empty and would print the same `x=`).
    let (out, err, code) = run_without_env_underscore("_y=full; builtin echo x=$_y");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x=full\n");
}

#[test]
fn set_option_updates_last_arg() {
    // Only `set --` stores its own value; `set -o` follows the generic path.
    let (out, err, code) = run("true hello; set -o noclobber; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "noclobber\n");
}

#[test]
fn nounset_binds_last_arg_so_underscore_is_never_unbound() {
    // The `$_` arm has no nounset check, and that is unobservable in `-c` mode:
    // `set -u` binds `_` to its own argument in fdshell exactly as in bash, so
    // `$_` is bound and prints `-u` on both.
    let (out, err, code) = run(r#"set -u; builtin echo "[$_]""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[-u]\n");
}

#[test]
fn eval_inner_commands_do_not_update_last_arg() {
    let (out, err, code) = run("true hello; eval \"true x y; builtin echo [$_]\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[hello]\n");
}

// The expanding intercepts hand their expanded field list to the `$_` frame
// (task #376). Every expectation below is a bash 5.3.9 measurement, and the
// fdshell answer matches it; the rows are quoted (`"$_"`) because a bare `[x]`
// argument is a glob pattern in both shells.

#[test]
fn eval_reports_its_expanded_word() {
    let (out, err, code) = run("V=hello; eval \"true $V\"; builtin echo \"$_\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "true hello\n");
}

#[test]
fn eval_reports_the_quoted_word_that_expanded_to_nothing() {
    // A fully quoted word that expands to nothing is an (empty) field, so `$_`
    // is empty — the fallback to the command word is only for no operand words.
    let (out, err, code) = run("eval \"$zz\"; builtin echo \"[$_]\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n");
}

#[test]
fn let_reports_the_expanded_expression() {
    let (out, err, code) = run("V='x=1'; let \"$V\"; builtin echo \"$_\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x=1\n");
}

#[test]
fn local_reports_the_consumed_word() {
    let (out, err, code) = run("f(){ V=hello; local \"x=$V\"; builtin echo \"$_\"; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x=hello\n");
}

#[test]
fn export_reports_the_expanded_word() {
    // `export`'s `$_` is bash's: the consumed word after expansion (task #712).
    for (script, wanted) in [
        ("v=hi; export x=$v; builtin echo \"$_\"", "x=hi\n"),
        (
            "export x=$(builtin echo OUT); builtin echo \"$_\"",
            "x=OUT\n",
        ),
        ("v=\"a b\"; export x=$v; builtin echo \"$_\"", "x=a b\n"),
        // A rejected operand is consumed too, named with its expanded value.
        (
            "export x-y=$(builtin echo OUT); builtin echo \"$_\"",
            "x-y=OUT\n",
        ),
        // A bare name carries no value to expand.
        ("export FOO; builtin echo \"$_\"", "FOO\n"),
        // The last operand is the last argument.
        ("export a=1 b=2; builtin echo \"$_\"", "b=2\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, wanted, "{script:?}: bash: same");
    }
    // No operand: the listing goes out first, and `$_` falls back to the command
    // word after it.
    let (out, err, code) = run("export; builtin echo \"$_\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out.lines().last(),
        Some("export"),
        "the command word is the fallback: {out:?}"
    );
}

#[test]
fn wait_reports_the_expanded_pid() {
    // The pid is whatever this run produced, so the row asserts that the two
    // halves of one line agree — bash prints the same pair.
    let (out, err, code) = run("sleep 0 & p=$!; wait $p; builtin echo \"$_=$p\"");
    assert_eq!(code, 0, "stderr={err:?}");
    let halves = out.trim().split('=').collect::<Vec<_>>();
    assert_eq!(halves.len(), 2, "stdout={out:?}");
    assert!(
        halves.first().is_some_and(|p| !p.is_empty()),
        "the pid must be printed, stdout={out:?}"
    );
    assert_eq!(halves.first(), halves.get(1), "the pid is the last field");
}

#[test]
fn source_reports_its_expanded_path() {
    let dir = scratch("last-arg-source");
    let path = dir.join("f.sh");
    std::fs::write(&path, "true\n").unwrap();
    let script = format!("f={}; source $f; builtin echo \"$_\"", path.display());
    let (out, err, code) = run(&script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("{}\n", path.display()));
}

#[test]
fn zero_field_expansion_falls_back_to_command_name() {
    // 0 fields: `cd` lands on `$HOME` and `$_` is the command word (bash's
    // answer too, measured). `$HOME` is a scratch dir — the hermetic sandbox
    // gives the test process no home to land on.
    let home = scratch("last-arg-zero-field-home");
    let (out, err, code) = run_env("cd $zz; builtin echo \"$_\"", &[("HOME", &home)]);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "cd\n");
}

#[test]
fn expanded_command_name_is_the_fallback() {
    // Word 0 arrives expanded (task #268's prehash), so the fallback word is the
    // expansion `cd`; the scratch `$HOME` is the directory the bare `cd` lands on.
    let home = scratch("last-arg-command-name-home");
    let (out, err, code) = run_env("V=cd; $V; builtin echo \"$_\"", &[("HOME", &home)]);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "cd\n");
}

// Bug #508 and bug #509: every surface reports `$_` through the one rule in
// `src/last_arg.rs`, each supplying its own consumed word list. Every row is a
// bash 5.3.9 measurement (2026-11-08), re-measured on the final script text.

#[test]
fn bare_set_positional_stores_the_dashdash_word() {
    // The rule sees every word `set --` consumed, the `--` word itself included;
    // the deque keeps taking only the words after it.
    for (script, want) in [
        ("set --; builtin echo \"[$_]\"", "[--]\n"),
        ("zz=; set -- $zz; builtin echo \"[$_]\"", "[--]\n"),
        ("zz=; set -- \"$zz\"; builtin echo \"[$_]\"", "[]\n"),
        ("set -- a; builtin echo \"[$_]\"", "[a]\n"),
        ("a=zeta; set -- x $a; builtin echo \"[$_]\"", "[zeta]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, want, "{script}");
    }
}

#[test]
fn function_call_reports_its_last_expanded_argument() {
    for (script, want) in [
        ("f(){ :; }; f a b; builtin echo \"[$_]\"", "[b]\n"),
        ("f(){ :; }; f \"$(true)\"; builtin echo \"[$_]\"", "[]\n"),
        ("zz=; f(){ :; }; f \"$zz\"; builtin echo \"[$_]\"", "[]\n"),
        ("f(){ false z; }; f a b; builtin echo \"[$_]\"", "[b]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, want, "{script}");
    }
}

#[test]
fn function_call_falls_back_to_the_command_word() {
    // The call's word 0 arrives expanded, so `$V` falls back to `f` — the same
    // rule `expanded_command_name_is_the_fallback` pins for the forked path.
    for (script, want) in [
        ("f(){ :; }; f; builtin echo \"[$_]\"", "[f]\n"),
        ("V=f; f(){ :; }; $V; builtin echo \"[$_]\"", "[f]\n"),
        ("zz=; f(){ :; }; f $zz; builtin echo \"[$_]\"", "[f]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, want, "{script}");
    }
}

#[test]
fn function_call_stamps_after_the_body_returns() {
    // Inner updates stay visible inside the body (the call is no `eval`/`source`
    // frame); the call's own value lands after the body returns, on every exit
    // path — including the `return` row.
    for (script, want) in [
        ("f(){ local x; }; f; builtin echo \"[$_]\"", "[f]\n"),
        (
            "f(){ V=hello; local \"x=$V\"; builtin echo \"inner=[$_]\"; }; f; builtin echo \"outer=[$_]\"",
            "inner=[x=hello]\nouter=[f]\n",
        ),
        (
            "g(){ :; }; f(){ g ig; builtin echo \"mid=[$_]\"; }; f oa; builtin echo \"[$_]\"",
            "mid=[ig]\n[oa]\n",
        ),
        (
            "f(){ true inner; return; }; f arg; builtin echo \"[$_]\"",
            "[arg]\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, want, "{script}");
    }
}

#[test]
fn pipeline_function_call_keeps_the_parents_value() {
    // A call in a pipeline stage runs inside the fork, and the parent keeps its
    // own `$_` — bash measures the same, like `pipeline_does_not_update_last_arg`.
    let (out, err, code) =
        run("f(){ :; }; builtin echo prev >/dev/null; f a b | cat; builtin echo \"[$_]\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[prev]\n");
}
