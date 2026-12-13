#![allow(clippy::unwrap_used)]

//! `unset name…` (task #290): the operands are **shell variable names**, and a
//! name no variable store holds is a **function** of that name (task #386's
//! priority); the `%` spelling keeps fdshell's fd namespace. Every bash column
//! below was measured with `bash -c` (5.3.9) and every fdshell column with
//! `target/debug/fdshell -c` on this task's branch before the rows were pinned:
//!
//! ```text
//! unset v                 bash rc 0 (v gone)      fdshell rc 0 (v gone)
//! unset v w               bash rc 0 (both gone)   fdshell rc 0
//! unset v; echo hi        bash `hi`               fdshell `hi`   (the statement survives)
//! unset                   bash rc 0, `$_`=unset   fdshell rc 0, `$_`=unset
//! v=q; unset v; ${v:-d}   bash `[d]`              fdshell `[d]`
//! unset no_such           bash rc 0, silent       fdshell rc 0, silent
//! unset -v v              bash rc 0, unsets v     fdshell rc 0, unsets v (`-v` names nothing)
//! unset 1 / - / 1abc / a-b / "" / '$#'
//!                           bash rc 0, silent     fdshell rc 0, silent (no identifier check)
//! unset -x                bash rc 2 `unset: -x: invalid option` +
//!                           `unset: usage: unset [-f] [-v] [-n] [name ...]`
//!                           fdshell rc 0, silent    ← divergence (5.3.20, #387)
//! v=1; unset -f v         bash `[1]` v stays       fdshell `[U]` v goes ← divergence (5.3.20, #387)
//! v=1; unset -n v         bash `[1]` v stays       fdshell `[U]` v goes ← divergence (5.3.20, #387)
//! f(){ :; }; unset -v f; f    bash `F` f stays    fdshell the call fails ← divergence (5.3.20, #387)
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
//! ```
//!
//! The two `IFS` rows were measured with the ambient `IFS` removed (`env -u IFS`),
//! and they are what the `IFS` pins below spell out as `NO_IFS`. The rows tagged
//! `5.3.20, #387` are task #387's re-measurement (bash 5.3.20, 2026-12-13) and own
//! the option rows of POSIX_COMPATIBILITY.md; the rest above stay task #290's
//! bash 5.3.9 rows.
//!
//! `-v` and `-f` stay **name-shaped** here (task #386): the keyword has no option
//! surface, so `unset -v v` unsets `v` because `-v` names nothing, and `unset -f f`
//! removes `f` through the no-option rule, not through an option parser. bash's
//! option rows (`-f`, `-v`, `-n`, `--`, and their rc-1/rc-2 error paths) are
//! documented by task #510.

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

/// bash 5.3.9 validates **no** operand of `unset`: `1`, `-`, `1abc`, `a-b`,
/// `$#`, `*`, `-v` are ordinary words, and the ones naming no variable are
/// silent no-ops. `unset 1` never touches `$1` (measured in both shells), and
/// `unset -v v` unsets `v` because `-v` is a word naming nothing. The one
/// measured divergence is option *validation*: `unset -x` is bash's rc-2
/// `invalid option` and fdshell's rc 0 (POSIX_COMPATIBILITY.md, "`unset`
/// validates no operand and has no option surface", task #387).
#[test]
fn every_operand_shape_bash_accepts_is_a_plain_name() {
    for script in [
        "unset 1",
        "unset -",
        "unset 1abc",
        "unset a-b",
        "unset '$#'",
        "unset '*'",
        "unset -x",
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
    let (out, err, code) = run("v=1; unset -v v; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[U]\n");
}

/// The three **option rows that reach the other namespace** (task #387, bash 5.3.20
/// measured 2026-12-13 — the header rows tagged `5.3.20, #387`): `-f`, `-v` and `-n`
/// are names here, so each one lands on the namespace bash's option parser would have
/// chosen for instead. Pinned **as measured, not fixed** — task #510 owns the option
/// surface — with bash's answer in every message. `unset -x` itself is a row of
/// `every_operand_shape_bash_accepts_is_a_plain_name`.
#[test]
fn the_option_words_reach_the_other_namespace_where_bash_does_not() {
    let (out, err, code) = run("v=1; unset -f v; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "[U]\n",
        "bash measures `[1]` — its `-f` is an option, not a name"
    );

    let (out, err, code) = run("v=1; unset -n v; builtin echo [${v:-U}]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        out, "[U]\n",
        "bash measures `[1]` — its `-n` makes a nameref"
    );

    let (out, err, code) = run("f(){ builtin echo F; }; unset -v f; f");
    assert_eq!(
        code, 1,
        "the call of the removed function fails: stderr={err:?}"
    );
    assert!(out.is_empty(), "stdout={out:?}");
    assert!(
        err.contains("not found"),
        "stderr={err:?} (bash measures `F` at rc 0 — its `-v` is an option, not a name)"
    );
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
