#![allow(clippy::unwrap_used)]

//! `unset [-f] [-v] [-n] [name …]` (tasks #290, #510): the option letters select
//! the namespace, every operand is a **shell variable name**, and a name no
//! variable store holds is a **function** of that name (task #386's priority);
//! the `%` spelling keeps fdshell's fd namespace. Every bash column below was
//! measured with `bash -c` (5.3.20) and every fdshell column with
//! `target/debug/fdshell -c` on this task's branch before the rows were pinned:
//!
//! ```text
//! unset v                 bash rc 0 (v gone)      fdshell rc 0 (v gone)
//! unset v w               bash rc 0 (both gone)   fdshell rc 0
//! unset v; echo hi        bash `hi`               fdshell `hi`   (the statement survives)
//! unset                   bash rc 0, `$_`=unset   fdshell rc 0, `$_`=unset
//! v=q; unset v; ${v:-d}   bash `[d]`              fdshell `[d]`
//! unset no_such           bash rc 0, silent       fdshell rc 0, silent
//! unset 1 / - / 1abc / a-b / "" / '$#'
//!                           bash rc 0, silent     fdshell rc 0, silent (no identifier check)
//! set -- x y; unset 1; $1 bash `x`                fdshell `x`
//! unset a b; echo $_      bash `b`                fdshell `b`
//! unset %v                bash rc 0 (a plain name)fdshell rc 0 (closes fd `%v`)  ← namespaces
//! f(){ :; }; unset f; f   bash `command not found` rc 127   fdshell the call fails, rc 1
//!                           (no variable of that name, so the function goes — parity
//!                           in shape, the rc-1-vs-127 family)
//! IFS(){ echo F; }; unset IFS; IFS
//!                           bash `F` rc 0                        fdshell `F` rc 0
//!                           (a store holds `IFS`, so the variable branch is taken)
//! IFS(){ echo F; }; unset IFS; unset IFS; IFS
//!                           bash `IFS: command not found` rc 127   fdshell the call fails, rc 1
//!                           (no store holds `IFS` any more — the "if that fails" half,
//!                           the rc-1-vs-127 family again)
//!
//! The option surface (task #510), every row measured in both shells:
//!
//! v=1; unset -v v         bash `[U]`              fdshell `[U]`
//! f(){ :; }; unset -f f; f    bash rc 127         fdshell the call fails, rc 1
//! v=1; unset -f v         bash `[1]` v stays      fdshell `[1]`
//! f(){ :; }; unset -v f; f    bash `F` f stays    fdshell `F`
//! v=1; unset -n v         bash `[1]` v stays      fdshell `[1]`  (no nameref store)
//! f(){ :; }; unset -fn f; f    bash removes f     fdshell removes f   (`-f` > `-n`)
//! v=1; unset -vn v        bash `[1]` v stays      fdshell `[1]`       (`-n` > `-v`)
//! unset -x                bash rc 2 `unset: -x: invalid option` +
//!                           `unset: usage: unset [-f] [-v] [-n] [name ...]`
//!                           fdshell the same pair, rc 2, the script runs on
//! unset -fx               bash `-x: invalid option` (the letter)   fdshell the same
//! unset -f -v / -fv       bash rc 1 `unset: cannot simultaneously unset a function
//!                           and a variable`, nothing unset          fdshell the same
//! unset -- x / -- -f x / -    bash rc 0                          fdshell rc 0
//! a=1; unset a -f         bash `[U]` (`-f` after an operand)     fdshell `[U]`
//! x=1; unset "-f" x       bash `[1]` (a quoted option word IS the option)
//!                           fdshell `[1]`
//! x=1; unset \-f x        bash `[1]`               fdshell `[U]`  ← the tokenizer keeps
//!                           the escape pair (#632), the one residual divergence
//! true seed; unset -f; echo $_
//!                           bash `[-f]`              fdshell `[unset]`  ← `$_` is the
//!                           last **operand** here, the last **word** in bash (#290)
//! ```
//!
//! The two `IFS` rows were measured with the ambient `IFS` removed (`env -u IFS`),
//! and they are what the `IFS` pins below spell out as `NO_IFS`.
//!
//! The no-option rule is task #386's and is unchanged: with no option letter a
//! name is a **variable first, a function second**. The option letters are task
//! #510's, and the two residual divergences above (`\-f`, `$_`) are recorded in
//! POSIX_COMPATIBILITY.md.

use std::process::{Command, Stdio};
use std::str;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const HELPER: &str = env!("EXEC_OK_PATH");

/// The helper dir first, then the ambient `PATH` (NixOS has no `/usr/bin`), so
/// the child-side `env`/`grep` of the environment rows resolve (the
/// `tests/cd_expand.rs` shape).
fn test_path() -> String {
    let path_dir = HELPER
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("/usr/bin");
    let ambient = std::env::var("PATH").unwrap_or_default();
    format!("{path_dir}:{ambient}")
}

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

/// `run` with the child's environment spelled out pair by pair (the shape of
/// `tests/cd_expand.rs::run_env`): a `"\0"` value **removes** the key, the only
/// way to hand the child no `HOME` at all. Every pair is applied over the
/// harness's own environment, which is what makes an *inherited* name the thing
/// `unset` has to take away.
fn run_env(env: &[(&str, &str)], script: &str) -> (String, String, i32) {
    let mut cmd = Command::new(BIN);
    cmd.args(["-c", script])
        .env("PATH", test_path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        if *value == "\0" {
            cmd.env_remove(key);
        } else {
            cmd.env(key, value);
        }
    }
    let output = cmd.output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// The `IFS` pins below spell the child environment out (the shape of
/// `tests/ifs_startup.rs`): the rows are exactly the ones an ambient `IFS` moves,
/// so none of them may rely on the harness's. `"\0"` **removes** the key.
const NO_IFS: &[(&str, &str)] = &[("IFS", "\0")];

/// The task's own table: a plain name names a shell variable, several operands
/// are applied left to right, and — the part that made this a bug — a parse
/// error used to kill the **whole statement**, so `unset v; echo hi` printed
/// nothing.
#[test]
fn plain_names_are_shell_variables() {
    let (out, err, code) = run("v=1; unset v; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[U]\n");
    let (out, err, code) = run("v=1; w=2; unset v w; builtin echo [${v:-U}][${w:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[U][U]\n", "every operand is applied");
    let (out, err, code) = run("v=q; unset v; builtin printf \"[%s]\" \"${v:-d}\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[d]", "the task's own row (`printf`, no newline)");
    let (out, err, code) = run("unset v; builtin echo hi");
    assert_eq!(code, 0, "the statement must survive: stderr={err:?}");
    assert_eq!(out, "hi\n");
}

/// No operands is a no-op at rc 0 (bash), and `$_` falls back to the command
/// word — the same fallback fdshell already has for `true`.
#[test]
fn bare_unset_is_a_noop() {
    let (out, err, code) = run("v=1; unset; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[1]\n");
    let (out, err, code) = run("true a; unset; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[unset]\n", "bash measures `[unset]`");
}

/// An unbound name is silent at rc 0: there is no error path for a name absent
/// from a store (bash 5.3.9, measured).
#[test]
fn unbound_names_are_silent() {
    for script in [
        "unset no_such_name",
        "unset no_such_name other_name",
        "unset %no_such_fd",
        "unset %arr[%no_such_fd]",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "script {script:?}: stderr={err:?}");
        assert!(out.is_empty(), "script {script:?}: stdout={out:?}");
    }
}

/// A shell-variable `unset` takes the name out of **every** store that holds
/// it: the value, the export attribute, and the child environment. bash 5.3.9
/// measured the same, both for a name the shell created and for an inherited
/// one (`HOME` is the inherited name the `cd` rows below depend on).
#[test]
fn export_and_the_environment_lose_the_name() {
    let (out, err, code) = run("v=1; export v; unset v; env | grep ^v=");
    assert_eq!(code, 1, "grep finds no line: stdout={out:?} {err:?}");
    assert!(out.is_empty(), "stdout={out:?}");

    let home = scratch("unset-env-home");
    let inherited = home.0.display().to_string();
    let env = [("HOME", inherited.as_str())];

    // The inherited row answers `$HOME` / `${HOME:-x}` (resolve::var_value) and
    // is exported by exec::environ::get_environ; only removing it from
    // `state.environ` takes the name away from both.
    let (out, err, code) = run_env(&env, "unset HOME; builtin echo [${HOME:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[U]\n");
    let (out, err, code) = run_env(&env, "unset HOME; env | grep ^HOME=");
    assert_eq!(code, 1, "the child env lost HOME: stdout={out:?} {err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
}

/// The `environ` half is what makes the bare `cd` fail after `unset HOME`:
/// the target lookup (`ShellState::var_value`) sees no `HOME` at all, and
/// fdshell reports rc 1 with the same words bash uses (`cd: HOME not set`).
#[test]
fn cd_after_unset_home_reports_home_not_set() {
    let home = scratch("unset-cd-home");
    let inherited = home.0.display().to_string();
    let (out, err, code) = run_env(&[("HOME", inherited.as_str())], "unset HOME; cd");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("HOME not set"), "stderr={err:?}");
}

/// `unset IFS` restores the **default** split set (space, tab, newline), it
/// does not leave the old separators in force; `$IFS` itself reads empty.
#[test]
fn unset_ifs_restores_the_default_split_set() {
    // A comma no longer splits…
    let (out, err, code) =
        run("IFS=,; set -- a,b; unset IFS; for w in $1; do builtin echo \"[$w]\"; done");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a,b]\n");
    // …and a space splits again.
    let (out, err, code) =
        run("IFS=,; unset IFS; set -- \"a b\"; for w in $1; do builtin echo \"[$w]\"; done");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a]\n[b]\n");
    let (out, err, code) = run("IFS=,; unset IFS; builtin echo \"[$IFS]\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[]\n");
}

/// After the unset the name is **unbound**, which `set -u` reports — for a name
/// the shell created and for an inherited one (the second row is the `environ`
/// half again). fdshell's rc is its shell-wide 1, not bash's 127 (the accepted
/// rc-1-vs-127 family).
#[test]
fn nounset_reports_the_name_unbound() {
    let (out, err, code) = run("set -u; v=1; unset v; builtin echo $v");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("v: unbound variable"), "stderr={err:?}");

    let (out, err, code) = run_env(&[("ZZ", "1")], "set -u; unset ZZ; builtin echo $ZZ");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("ZZ: unbound variable"), "stderr={err:?}");
}

/// bash validates **no** operand of `unset`: `1`, `-`, `1abc`, `a-b`, `$#`, `*`
/// are ordinary words, and the ones naming no variable are silent no-ops.
/// `unset 1` never touches `$1` (measured in both shells). The option *words*
/// left this list in task #510 — `-x` is bash's rc-2 `invalid option` and
/// `-v` selects the variable namespace — and they are pinned by
/// `an_invalid_option_is_bashs_pair_and_the_script_continues` and
/// `each_option_letter_reaches_its_own_namespace`. What stays here is the
/// leniency half: no identifier check on an operand (#166/#387 own it).
#[test]
fn every_operand_shape_bash_accepts_is_a_plain_name() {
    for script in [
        "unset 1",
        "unset -",
        "unset 1abc",
        "unset a-b",
        "unset '$#'",
        "unset '*'",
        "unset \"\"",
        "unset \"a b\"",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "script {script:?}: stderr={err:?}");
        assert!(out.is_empty(), "script {script:?}: stdout={out:?}");
    }

    let (out, err, code) = run("set -- x y; unset 1; builtin echo $1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x\n");
}

/// The option surface (task #510): each letter reaches **its own namespace** and
/// nothing else. bash 5.3.20 measured every row on this host (2026-12-14):
/// `-f` the function store, `-v` the variable stores, and `-n` — a nameref store
/// fdshell does not have — removes nothing. The precedence is `-f` > `-n` > `-v`.
#[test]
fn each_option_letter_reaches_its_own_namespace() {
    // `-f` takes a function and leaves a variable of the same name bound.
    let (out, err, code) = run("f(){ builtin echo F; }; unset -f f; f");
    assert_eq!(
        code, 1,
        "the call of the removed function fails: stderr={err:?}"
    );
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("not found"), "stderr={err:?}");

    let (out, err, code) = run("v=1; unset -f v; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[1]\n", "`-f` never reaches a variable");

    // `-v` takes the variable and leaves a function of the same name defined.
    let (out, err, code) = run("v=1; unset -v v; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[U]\n");

    let (out, err, code) = run("f(){ builtin echo F; }; unset -v f; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "F\n", "`-v` never reaches a function");

    // `-n` removes nothing: fdshell has no nameref store (POSIX_COMPATIBILITY.md).
    let (out, err, code) = run("v=1; w=2; unset -n v; builtin echo [${v:-U}][${w:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[1][2]\n");

    let (out, err, code) = run("f(){ builtin echo F; }; unset -n f; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "F\n");

    // The precedence: `-f` beats `-n`, and `-n` beats `-v`.
    let (out, err, code) = run("f(){ builtin echo F; }; unset -fn f; f");
    assert_eq!(code, 1, "`-f` beats `-n`: stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");

    let (out, err, code) = run("v=1; unset -vn v; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[1]\n", "`-n` beats `-v`");

    // The `$_` divergence (POSIX_COMPATIBILITY.md): bash's `$_` is the last
    // **word**, fdshell's is the last **operand** with the command word as
    // fallback (task #290), so an option-only statement answers `[unset]` where
    // bash answers the option word.
    let (out, err, code) = run("true seed; unset -f; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[unset]\n", "bash measures `[-f]`");
}

/// An invalid option is a **run-time** usage error, not a parse error (task
/// #510): bash's pair of lines at status 2, nothing unset, and the script runs
/// on — a parse-level rejection would lose the whole statement (LESSONS, task
/// #290). The message names the **letter**, not the cluster.
#[test]
fn an_invalid_option_is_bashs_pair_and_the_script_continues() {
    let (out, err, code) = run("unset -x");
    assert_eq!(code, 2, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(
        err.contains("unset: -x: invalid option")
            && err.contains("unset: usage: unset [-f] [-v] [-n] [name ...]"),
        "stderr={err:?}"
    );

    let (out, err, code) = run("unset -x; builtin echo hi");
    assert_eq!(code, 0, "the script runs on: stderr={err:?}");
    assert_eq!(out, "hi\n");

    let (out, err, code) = run("y=1; unset -x y; builtin echo [${y:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[1]\n", "nothing is unset");

    let (_out, err, code) = run("unset -fx");
    assert_eq!(code, 2, "stderr={err:?}");
    assert!(
        err.contains("unset: -x: invalid option"),
        "the letter, not the cluster: stderr={err:?}"
    );
}

/// `-f` with `-v` is bash's conflict line at status **1** (not 2), nothing
/// unset, and the script runs on (task #510, bash 5.3.20 measured).
#[test]
fn the_function_and_variable_options_together_are_a_conflict() {
    for script in ["unset -f -v", "unset -fv", "unset -vf", "unset -fnv f"] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "script {script:?}: stderr={err:?}");
        assert!(out.is_empty(), "script {script:?}: stdout={out:?}");
        assert!(
            err.contains("unset: cannot simultaneously unset a function and a variable"),
            "script {script:?}: stderr={err:?}"
        );
    }

    let (out, err, code) = run("v=1; unset -fv v; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "the script runs on: stderr={err:?}");
    assert_eq!(out, "[1]\n", "nothing is unset");
}

/// The word-boundary rows the shared grammar already owns (task #694), measured
/// against bash 5.3.20: `--` ends the options and is consumed, a lone `-` is a
/// name, and the first operand stops the scan — so an option word written after
/// an operand is a name.
#[test]
fn the_option_scan_stops_at_the_first_operand() {
    for script in ["unset -- x", "unset -- -f x", "unset -"] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "script {script:?}: stderr={err:?}");
        assert!(out.is_empty(), "script {script:?}: stdout={out:?}");
    }

    let (out, err, code) = run("a=1; unset a -f; builtin echo [${a:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[U]\n", "`-f` after an operand is a name");
}

/// A **quoted** option word is the option, not a name (task #510): bash removes
/// quotes as part of ordinary word expansion and *then* runs `internal_getopt`,
/// and fdshell's tokenizer has already removed them — the same rule `command`
/// and `type` follow. The one residual divergence is the escape pair, which the
/// tokenizer keeps in the word text (`unset \-f x` is a name here, an option in
/// bash); that is the tokenizer's escape-fold rule (#632), unchanged by this
/// task.
#[test]
fn a_quoted_option_word_is_the_option() {
    let (out, err, code) = run("x=1; unset \"-f\" x; builtin echo [${x:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[1]\n", "the quoted `-f` is the option");

    let (out, err, code) = run("x=1; unset '-f' x; builtin echo [${x:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[1]\n", "single quotes likewise");

    let (out, err, code) = run("f(){ builtin echo F; }; unset \"-v\" f; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "F\n", "and the quoted `-v` reaches the variable");

    let (_out, err, code) = run("unset \"-x\"");
    assert_eq!(code, 2, "stderr={err:?}");
    assert!(err.contains("unset: -x: invalid option"), "stderr={err:?}");

    let (out, err, code) = run("x=1; unset \\-f x; builtin echo [${x:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "[U]\n",
        "the escape pair stays in the word text (bash measures `[1]`, #632)"
    );
}

/// The `%` capture stays **orthogonal** to the options (task #510): `%name` and
/// `%arr[%src]` keep the fd arms whatever the letters are, because the `%` = fd
/// namespace rule (STYLE §5) is a third namespace the option letters never
/// reach. bash has no `%` spelling, so these rows are fdshell's own.
#[test]
fn the_fd_arms_are_orthogonal_to_the_option_letters() {
    let (out, err, code) =
        run("builtin openat2 --flags O_RDONLY /dev/null %>%f; unset -f %f; builtin statx %f");
    assert_eq!(code, 1, "the descriptor is closed: stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("fd variable"), "stderr={err:?}");

    let (out, err, code) =
        run("builtin openat2 --flags O_RDONLY /dev/null %>%f; unset -v %f; builtin statx %f");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("fd variable"), "stderr={err:?}");
}

/// Function frames need no change: `local v` records its first-touch value, so
/// `unset v` inside a call leaves the name unset **for the call** and the
/// caller's value comes back at return (bash's rows, measured).
#[test]
fn a_function_frame_restores_the_callers_value() {
    let (out, err, code) =
        run("v=pre; f(){ local v=1; unset v; builtin echo ${v:-U}; }; f; builtin echo ${v:-U}");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "U\npre\n");
}

/// `$_` is the **last operand's** stored name: the word as written for a shell
/// variable, `%`-stripped for an fd one (the rule
/// `tests/last_arg.rs::unset_updates_last_arg` pins), and the array name for
/// `%arr[%src]`.
#[test]
fn last_arg_is_the_last_operand_name() {
    let (out, err, code) = run("true seed; unset a b; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[b]\n", "bash measures `[b]`");
    let (out, err, code) = run("true seed; unset v %f; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[f]\n");
    let (out, err, code) = run("true seed; unset %a[%c]; builtin echo [$_]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a]\n");
}

/// The namespaces stay separate (`%` = fd, STYLE §5): a plain-name `unset`
/// closes no descriptor, and the fd form still closes the descriptor, drops an
/// fd array of that name and removes a single array entry.
#[test]
fn the_fd_namespace_stays_the_fd_namespace() {
    // A plain-name unset of the *same* name leaves the descriptor alone.
    let (out, err, code) = run(
        "builtin openat2 --flags O_RDONLY /dev/null %>%x; x=1; unset x; builtin statx %x; builtin echo [${x:-U}]",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.starts_with("kind=char"), "stdout={out:?}");
    assert!(out.ends_with("[U]\n"), "stdout={out:?}");

    // `%name` closes the descriptor: the next use reports the fd variable as
    // unset (the `tests/statx.rs` shape) at rc 1.
    let (out, err, code) =
        run("builtin openat2 --flags O_RDONLY /dev/null %>%f; unset %f; builtin statx %f");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("fd variable"), "stderr={err:?}");

    // One array entry goes, the array stays; the whole array goes with `%name`.
    let (out, err, code) = run(
        "builtin pipe %rd>%r %wr>%w; %a+=%r; %a+=%w; unset %a[%r]; for %x in %a; do builtin echo x; done; unset %a; builtin echo empty; for %x in %a; do builtin echo y; done",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x\nempty\ny\n", "one entry, then the array is gone");
}

/// bash's no-option rule, now fdshell's too (task #386): `unset` tries the
/// **variable** namespace first and only when the name is not a variable does it
/// remove a **function** of that name — `bash -c 'help unset'` says it outright.
/// A name in both stores therefore keeps its function; a pure-function name is
/// gone, and its call lands on fdshell's shell-wide **rc 1** (the rc-1-vs-127
/// family) with no output from the function.
#[test]
fn a_bare_unset_names_a_variable_first_and_a_function_second() {
    let (out, err, code) = run("f(){ builtin echo F; }; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "F\n", "the definition alone still runs");

    let (out, err, code) = run("f(){ builtin echo F; }; unset f; f");
    assert_eq!(
        code, 1,
        "the function was removed, so the call fails: stderr={err:?}"
    );
    assert!(
        out.is_empty(),
        "no output from the removed function: stdout={out:?}"
    );
    assert!(err.contains("not found"), "stderr={err:?}");

    let (out, err, code) =
        run("f=V; f(){ builtin echo F; }; unset f; builtin echo \"[${f:-U}]\"; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "[U]\nF\n",
        "the variable goes, the function runs — bash too"
    );
}

/// The frame asymmetry (task #386, measured in both shells): a `local` in the
/// frame makes the name a variable, so the function survives the `unset`; a frame
/// that removes a name which is **only** a function removes it **globally** —
/// definitions are not frame-scoped, so the removal outlives the call that
/// performed it (which is exactly what bash measures, so a frame-restore
/// implementation is caught here).
#[test]
fn a_function_removal_outlives_the_frame_that_performed_it() {
    let (out, err, code) =
        run("f(){ builtin echo F; }; g(){ local f=L; unset f; builtin echo \"[${f:-U}]\"; }; g; f");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "[U]\nF\n",
        "a local is a variable, so the function stays"
    );

    let (out, err, code) = run("f(){ builtin echo F; }; g(){ unset f; }; g; f");
    assert_eq!(code, 1, "the removal outlives the frame: stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(err.contains("not found"), "stderr={err:?}");
}

/// Positionals are **not** variables for `unset`, so a numeric name that is a
/// function is the function's, and `unset 1` takes it away while `$1` stays
/// (task #386; the same rows with no function defined are pinned by
/// `every_operand_shape_bash_accepts_is_a_plain_name`).
#[test]
fn a_positional_name_is_not_a_variable_so_the_function_goes() {
    let (out, err, code) =
        run("set -- a b; 1(){ builtin echo F; }; unset 1; builtin echo \"[${1:-U}]\"; 1");
    assert_eq!(
        code, 1,
        "the call of the removed function fails: stderr={err:?}"
    );
    assert_eq!(
        out, "[a]\n",
        "$1 is intact, the function's own output is absent"
    );
    assert!(err.contains("not found"), "stderr={err:?}");
}

/// A function named `IFS` **survives** `unset IFS`: `IFS` is a variable for
/// `unset` **while a store holds it**, and at this point the startup seed
/// (task #388) is what holds it — so the variable branch is taken and the function
/// store is untouched (task #386, measured in both shells). The pin below is the
/// half where no store holds the name any more.
#[test]
fn a_function_named_ifs_survives_unset_ifs() {
    let (out, err, code) = run("IFS(){ builtin echo F; }; unset IFS; IFS");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "F\n", "bash measures the same");
}

/// The **second** `unset IFS` — with no store holding the name since the first took
/// the seed away — is where bash's "and if that fails, tries to unset a function"
/// applies, and the function goes (task #512, the header's two `IFS` rows). A name
/// a store holds stays the variable's own: the `IFS=,` row and the single-unset row
/// both leave the function running. Every row runs with the ambient `IFS` removed,
/// and the failing call lands on fdshell's shell-wide rc 1 (the rc-1-vs-127 family).
#[test]
fn a_second_unset_ifs_reaches_the_function_store() {
    let (out, err, code) = run_env(NO_IFS, "IFS=,; IFS(){ builtin echo F; }; unset IFS; IFS");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "F\n",
        "the assignment is a store entry, so the function stays"
    );

    let (out, err, code) = run_env(NO_IFS, "IFS(){ builtin echo F; }; unset IFS; IFS");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "F\n", "the startup seed is the store entry here");

    let (out, err, code) = run_env(
        NO_IFS,
        "IFS(){ builtin echo F; }; unset IFS; unset IFS; IFS",
    );
    assert_eq!(
        code, 1,
        "the call of the removed function fails: stderr={err:?}"
    );
    assert!(
        out.is_empty(),
        "no output from the removed function: stdout={out:?}"
    );
    assert!(err.contains("not found"), "stderr={err:?}");
}

/// A **quoted** operator word is word data, so it names an operand and the
/// statement creates no file (task #181): `unset '>x'` answers exactly like
/// `unset nosuchname` — rc 0, silent, nothing to unset. bash 5.3.20 (measured) is
/// the same. Unquoted, the same word is a redirection and the row lives in
/// `tests/redirect_scope.rs`.
#[test]
fn a_quoted_operator_word_stays_an_operand() {
    let (out, err, code) = run("v=keep; unset '>x'; test -e x; echo created=$?; echo v=[$v]");
    assert_eq!(
        (out.as_str(), code),
        ("created=1\nv=[keep]\n", 0),
        "stderr={err:?}"
    );
}

/// `unset name[idx]` (task #532): one element of the shell string array, the
/// array left in place. An entry is a **variable**, so `-v` and no letter reach
/// it and `-f`/`-n` do not; a subscript past the end removes nothing, and a
/// scalar's index 0 takes the scalar away, export attribute included. bash
/// 5.3.20 measured every row on this host.
#[test]
fn an_array_entry_is_one_element_of_the_array() {
    for (script, want) in [
        ("a=(1 2); unset a[1]; echo [${a[@]}]", "[1]\n"),
        ("a=(1 2); unset 'a[1]'; echo [${a[@]}] ${#a[@]}", "[1] 1\n"),
        ("a=(1 2); unset a[0]; echo [${a[@]}]", "[2]\n"),
        ("a=(1 2); unset a[9]; echo [${a[@]}]", "[1 2]\n"),
        ("a=(1 2); unset 'a[-1]'; echo [${a[@]}]", "[1]\n"),
        ("a=(1 2); unset -v a[1]; echo [${a[@]}]", "[1]\n"),
        ("a=(1 2); unset -f a[1]; echo [${a[@]}]", "[1 2]\n"),
        ("a=(1 2); unset -n a[1]; echo [${a[@]}]", "[1 2]\n"),
        ("a=hello; unset a[0]; echo [${a[@]}] [$a]", "[] []\n"),
        ("unset a[1]; echo [${a[@]}]", "[]\n"),
        ("a=(1 2); unset 'a[1]' b; echo [${a[@]}]", "[1]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (want, 0),
            "{script:?}: stderr={err:?}"
        );
    }
}

/// `$_` after an array-entry operand is the **array** name (#290's rule for
/// `%arr[%src]`).
#[test]
fn an_array_entry_reports_the_array_name() {
    let (out, err, code) = run("a=(1 2); unset a[1]; echo [$_]");
    assert_eq!((out.as_str(), code), ("[a]\n", 0), "stderr={err:?}");
}
