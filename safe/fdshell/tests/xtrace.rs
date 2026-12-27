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

/// The accepted divergence, pinned here and in `set_plus_x_stops_tracing`:
/// fdshell prints the **enabling** `set -x` itself, where measured bash 5.3.20
/// prints nothing for it (xtrace is off when the command runs) and prints
/// `set +x`. The trace of the commands that follow is the same in both.
#[test]
fn set_dash_x_traces_commands_on_stderr() {
    let (out, err, code) = run("set -x; builtin echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    assert!(err.contains("+ set -x"), "stderr={err:?}");
    assert!(err.contains("+ echo hi"), "stderr={err:?}");
}

#[test]
fn set_plus_x_stops_tracing() {
    let (_out, err, code) = run("set -x; set +x; builtin echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ set -x"), "stderr={err:?}");
    // bash traces the disabling command itself.
    assert!(err.contains("+ set +x"), "stderr={err:?}");
    assert!(!err.contains("+ echo hi"), "stderr={err:?}");
}

#[test]
fn xtrace_shows_expanded_args() {
    let (_out, err, code) = run("X=1; set -x; builtin echo $X");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ echo 1"), "stderr={err:?}");
}

#[test]
fn xtrace_covers_intercepts() {
    let (_out, err, code) = run("set -x; shift; builtin echo ok");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ shift"), "stderr={err:?}");
}

#[test]
fn xtrace_covers_pipeline_stages() {
    let (_out, err, code) = run("set -x; builtin echo a | builtin echo b");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ echo a"), "stderr={err:?}");
    assert!(err.contains("+ echo b"), "stderr={err:?}");
}

#[test]
fn xtrace_covers_multi_argument_pipeline_stages() {
    let (_out, err, code) = run("set -x; builtin echo a b | builtin echo c d");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ echo a b"), "stderr={err:?}");
    assert!(err.contains("+ echo c d"), "stderr={err:?}");
}

#[test]
fn xtrace_off_traces_nothing() {
    let (_out, err, code) = run("times");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(!err.contains("+ times"), "stderr={err:?}");
}

#[test]
fn xtrace_settable_via_set_dash_o() {
    let (_out, err, code) = run("set -o xtrace; builtin echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ echo hi"), "stderr={err:?}");
    let (_out, err, code) = run("shopt -s xtrace; builtin echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ echo hi"), "stderr={err:?}");
}

/// `set -x` on a joined list (task #492, POSIX #2.9): one statement, and only the
/// commands that run are traced — the short-circuited side leaves no trace line,
/// exactly as on the same-line spelling. Measured 2026-10-30 against bash 5.3.9
/// and this build.
#[test]
fn xtrace_of_a_joined_cond_list_traces_only_what_runs() {
    for (script, ran, skipped, rc) in [
        ("set -x; false &&\necho b", "false", "echo b", 1),
        ("set -x; true ||\necho b", "true", "echo b", 0),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", rc), "{script}: {err}");
        assert!(err.contains(ran), "{script}: {ran} ran: {err}");
        assert!(
            !err.contains(skipped),
            "{script}: {skipped} was skipped: {err}"
        );
    }
}

/// The append-mode span rule of task #138 seen through xtrace: a keyword
/// block's span stops at the closing keyword's separator, so the heredoc body
/// lines leave the span and `set -x` traces only the command text (master
/// traced the pre-block region `bodyX\nX\nbodyA` for the condition's `cat`).
/// Both rows measured 2026-11-30 against bash 5.3.9 and this build: bash's
/// stderr is `+ cat` / `+ cat` / `+ echo y` / `+ cat` for the first script and
/// `+ true` / `+ cat` / `+ cat` / `+ echo y` / `+ cat` for the second; fdshell
/// adds its own leading `+ set -x` line (already pinned by
/// `set_dash_x_traces_commands_on_stderr`), so whole-stream byte identity is
/// not claimed. (LESSONS: "A heredoc body is a property of the logical line")
#[test]
fn a_block_heredoc_trace_stays_the_command_text() {
    for (script, stderr) in [
        (
            "set -x; cat <<X; if cat <<A; then echo y; fi; cat <<B\nbodyX\nX\nbodyA\nA\nbodyB\nB",
            "+ set -x\n+ cat\n+ cat\n+ echo y\n+ cat\n",
        ),
        (
            "set -x; if true; then cat <<X; if cat <<A; then echo y; fi; cat <<B; fi\nbodyX\nX\nbodyA\nA\nbodyB\nB",
            "+ set -x\n+ true\n+ cat\n+ cat\n+ echo y\n+ cat\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), code),
            ("bodyX\nbodyA\ny\nbodyB\n", stderr, 0),
            "{script}"
        );
    }
}

/// The same run with the environment's `PS4` set (`Some`) or absent (`None`) — the
/// two halves of the variable lookup: an inherited `PS4=X fdshell -c …` answers
/// through the `environ` snapshot, an absent one through the read-time default
/// (task #621; every row below measured 2026-11-20 against bash 5.3.9 and this
/// build, and the rows the shells disagree on say so).
fn run_ps4(ps4: Option<&str>, script: &str) -> (String, String, i32) {
    let mut command = Command::new(BIN);
    command
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    match ps4 {
        Some(value) => {
            command.env("PS4", value);
        }
        None => {
            command.env_remove("PS4");
        }
    }
    let output = command.output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

#[test]
fn ps4_from_the_environment_is_the_prefix() {
    // bash: `PS4='* ' bash -c 'set -x; echo hi'` → `* echo hi`.
    let (out, err, code) = run_ps4(Some("* "), "set -x; echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert!(err.contains("* echo hi"), "stderr={err:?}");
}

#[test]
fn ps4_assigned_as_a_command_is_the_prefix() {
    // bash: `PS4='[x] '; set -x; echo hi` → `[x] echo hi`. The single quotes keep
    // the stored bytes raw in both shells, so the row pins the same input.
    let (out, err, code) = run_ps4(None, "PS4='[x] '; set -x; echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert!(err.contains("[x] echo hi"), "stderr={err:?}");
}

#[test]
fn ps4_escapes_decode_before_the_prefix_is_drawn() {
    // bash: `PS4='A\aeB\n' …` → `A\x07B` and a real newline, so the `\n` splits the
    // trace line in both shells.
    let (_out, err, code) = run_ps4(Some("A\\aeB\\n"), "set -x; echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("A\u{7}eB\necho hi"), "stderr={err:?}");
}

#[test]
fn ps4_is_expanded_at_each_use() {
    // bash: `v=V; PS4='[$v] '; set -x; v=W; echo hi` → `[V] v=W` then `[W] echo hi`
    // — the value is re-expanded per line, not stored expanded. bash's `[V] v=W` row
    // is the known "a plain assignment is not traced here" divergence, so the pin is
    // the last trace line.
    let (_out, err, code) = run_ps4(None, "v=V; PS4='[$v] '; set -x; v=W; echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("[W] echo hi"), "stderr={err:?}");
}

#[test]
fn a_command_substitution_in_ps4_runs_per_line() {
    // bash: `PS4='A\ae$(echo S) ' …` → `A\u{7}eS echo hi`. fdshell draws that line
    // with the same bytes; the difference is the road — the `$( … )` child inherits
    // xtrace and traces its own command, so a `PS4` naming a command substitution
    // prints a line per nested level here, where bash's prompt expansion prints
    // nothing (README, task #621). The pin is the line both shells agree on.
    let (_out, err, code) = run_ps4(Some("A\\ae$(echo S) "), "set -x; echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("A\u{7}eS echo hi"), "stderr={err:?}");
}

#[test]
fn ps4_follows_the_promptvars_shopt() {
    // Measured: the shopt gates `PS4` as it gates `PS1`/`PS2` — off, the stored
    // bytes are drawn as they stand; on (the default) they expand. fdshell agrees
    // on both rows.
    let (_out, err, code) = run_ps4(
        None,
        "v=V; shopt -u promptvars; PS4='[$v] '; set -x; echo hi",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("[$v] echo hi"), "stderr={err:?}");
    let (_out, err, code) = run_ps4(
        None,
        "v=V; shopt -s promptvars; PS4='[$v] '; set -x; echo hi",
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("[V] echo hi"), "stderr={err:?}");
}

#[test]
fn a_set_empty_ps4_draws_no_prefix() {
    // bash: `PS4=; set -x; echo hi` → `echo hi`, no prefix. Both shells print the
    // `set -x` line fdshell has always printed for it, so both trace lines here
    // start at column 0.
    let (out, err, code) = run_ps4(None, "PS4=; set -x; echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert_eq!(err, "set -x\necho hi\n");
}

#[test]
fn bash_command_in_ps4_expands_empty_here() {
    // bash: `PS4='[${BASH_COMMAND}] ' …` → `[echo hi] echo hi`, because bash
    // maintains its `BASH_*` variables per trace line. Here the three are ordinary
    // variables and an unset one expands empty — an assigned one works in both
    // shells (README, task #621).
    let (_out, err, code) = run_ps4(None, "PS4='[${BASH_COMMAND}] '; set -x; echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("[] echo hi"), "stderr={err:?}");
}

#[test]
fn an_unset_ps4_is_no_variable_here() {
    // bash *seeds* `PS4` as a real variable: `echo [$PS4]` answers `[+ ]` there and
    // `[]` here, and after `PS4=Z; unset PS4` bash traces with no prefix while the
    // read-time fallback draws `+ ` here (decision D-621-1; the seed row is the
    // alternative the plan left open).
    let (out, err, code) = run_ps4(None, "unset PS4; echo [$PS4]");
    assert_eq!((out.as_str(), code), ("[]\n", 0), "stderr={err:?}");
    let (out, err, code) = run_ps4(None, "PS4=Z; unset PS4; set -x; echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert!(err.contains("+ echo hi"), "stderr={err:?}");
}

#[test]
fn a_failing_expansion_in_ps4_is_reported_and_the_shell_continues() {
    // bash reports `nope: unbound variable` for that script and exits. Here the
    // prompt layer's existing rule applies and is inherited for free: report, paste
    // the run unexpanded, keep going — the nounset-at-assignment family, not a new
    // `PS4` rule.
    let (out, err, code) = run_ps4(None, "set -u; PS4='[$nope] '; set -x; echo hi");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert!(err.contains("nope: unbound variable"), "stderr={err:?}");
    assert!(err.contains("[$nope] echo hi"), "stderr={err:?}");
}

/// Task #782: an expanding intercept traces the field list the handler
/// consumed, not the words as written (bash 5.3.20: `+ read -p 'P[V]' x` —
/// fdshell joins the expanded fields unquoted, so the pin is `P[V]`).
#[test]
fn intercept_traces_the_expanded_read_prompt() {
    let (_out, err, code) = run("v=V; set -x; read -p \"P[$v]\" x <<< hi; builtin echo \"got $x\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ read -p P[V] x"), "stderr={err:?}");
    assert!(!err.contains("P[$v]"), "stderr={err:?}");
    assert!(
        err.find("+ read -p P[V] x")
            .is_some_and(|i| i < err.find("+ echo got hi").unwrap_or(usize::MAX)),
        "the trace precedes the command's output: {err:?}"
    );
}

#[test]
fn intercept_traces_the_expanded_exit_code() {
    let (_out, err, code) = run("c=7; set -x; exit $c");
    assert_eq!(code, 7, "stderr={err:?}");
    assert!(err.contains("+ exit 7"), "stderr={err:?}");
    assert!(!err.contains("exit $c"), "stderr={err:?}");
}

/// One expanded row per family from the README expansion list (task #782).
#[test]
fn intercepts_trace_the_expanded_fields() {
    for (script, trace) in [
        ("d=/tmp; set -x; cd $d", "+ cd /tmp"),
        (
            "opt=histexpand; set -x; shopt -s $opt",
            "+ shopt -s histexpand",
        ),
        ("v=hi; set -x; export x=$v", "+ export x=hi"),
        ("n=1; set -- a b; set -x; shift $n", "+ shift 1"),
        ("u=1024; set -x; ulimit -n $u", "+ ulimit -n 1024"),
        ("f=echo; set -x; alias v=$f", "+ alias v=echo"),
        (
            "set -- -a; opts=ab; set -x; getopts $opts nm",
            "+ getopts ab nm",
        ),
        ("n=ls; set -x; hash $n", "+ hash ls"),
        ("v=hi; set -x; declare x=$v", "+ declare x=hi"),
        ("e='x=2'; set -x; let $e", "+ let x=2"),
        ("v=hi; set -x; : $v", "+ : hi"),
        (
            "set -x; trap 'builtin echo t' EXIT",
            "+ trap builtin echo t EXIT",
        ),
        ("f(){ set -x; local x=1; }; f", "+ local x=1"),
    ] {
        let (_out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err:?}");
        assert!(err.contains(trace), "{script}: want {trace:?} in {err:?}");
    }
    // `jobs %$n`: the `$` part expands, the `%` stays (PercentArm::Off).
    let (_out, err, code) = run("builtin echo hi & n=1; set -x; jobs %$n; wait");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ jobs %1"), "stderr={err:?}");
    // `wait $!` traces the pid it consumed.
    let (_out, err, code) = run("builtin echo hi & set -x; wait $!; builtin echo done");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(
        err.contains("+ wait ") && !err.contains("+ wait $!"),
        "stderr={err:?}"
    );
}

/// The outer line precedes the inner run for `eval` and `timeout` (task #782).
#[test]
fn eval_and_timeout_trace_the_outer_line_first() {
    let (_out, err, code) = run("set -x; eval 'builtin echo inner'");
    assert_eq!(code, 0, "stderr={err:?}");
    let (outer, inner) = ("+ eval builtin echo inner", "+ echo inner");
    assert!(
        err.contains(outer)
            && err.contains(inner)
            && err
                .find(outer)
                .is_some_and(|i| i < err.find(inner).unwrap_or(usize::MAX)),
        "stderr={err:?}"
    );
    let (_out, err, code) = run("set -x; timeout 5 echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    let (outer, inner) = ("+ timeout 5 echo hi", "+ echo hi");
    assert!(
        err.contains(outer)
            && err.contains(inner)
            && err
                .find(outer)
                .is_some_and(|i| i < err.find(inner).unwrap_or(usize::MAX)),
        "stderr={err:?}"
    );
}

/// `declare -a m=(…)` traces the single consumed-word line (task #782): the
/// flag words plus the array name, and no raw `m=(1 2 )` line and no bash
/// assignment line.
#[test]
fn declare_array_traces_one_consumed_word_line() {
    let (_out, err, code) = run("set -x; declare -a m=(1 2)");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ declare -a m\n"), "stderr={err:?}");
    assert!(!err.contains("m=(1 2"), "stderr={err:?}");
}

/// `set` traces the expanded operands, but still gates on the option state
/// in force before the actions apply (task #782).
#[test]
fn set_traces_expanded_operands_before_applying() {
    let (_out, err, code) = run("v=world; set -x; set -e hello $v; builtin echo \"$1 $2\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ set -e hello world"), "stderr={err:?}");
    let (_out, err, code) = run("set -xf; builtin echo hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(!err.contains("+ set -xf"), "stderr={err:?}");
    assert!(err.contains("+ echo hi"), "stderr={err:?}");
}

/// The raw trio and the `cd %name` path keep the raw-words trace (task #782).
#[test]
fn raw_intercepts_trace_the_words_as_written() {
    let (_out, err, code) = run("set -x; times");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ times"), "stderr={err:?}");
    let (_out, err, code) = run("set -x; become true");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ become true"), "stderr={err:?}");
    let (_out, err, _code) = run("builtin memfd %>%d; set -x; cd %d");
    assert!(err.contains("+ cd %d"), "stderr={err:?}");
    // `exec` is raw too: the trace shows `$x` as written, even though the
    // replacer then runs the expanded `true`.
    let (_out, err, code) = run("x=true; set -x; exec $x");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ exec $x"), "stderr={err:?}");
    assert!(!err.contains("+ exec true"), "stderr={err:?}");
}

/// The remaining expanding families (task #782): each trace shows the
/// expanded fields, not the words as written. `bg`/`fg` trace before their
/// no-job-control bail in a non-interactive run, so those rows pin the
/// trace only, not the exit code.
#[test]
fn more_intercepts_trace_the_expanded_fields() {
    for (script, trace, raw) in [
        ("s=%1; set -x; bg $s", "+ bg %1", "bg $s"),
        ("s=%1; set -x; fg $s", "+ fg %1", "fg $s"),
        ("n=-l; set -x; fc $n", "+ fc -l", "fc $n"),
        ("n=1; set -x; history $n", "+ history 1", "history $n"),
        (
            "pat=TERM; set -x; envfilter --allow $pat; envfilter --clear",
            "+ envfilter --allow TERM",
            "envfilter --allow $pat",
        ),
        (
            "alias v=\"echo hi\"; n=v; set -x; unalias $n",
            "+ unalias v",
            "unalias $n",
        ),
        (
            "k=&j; builtin true &>&j; set -x; waitpid $k; builtin echo reaped=$?",
            "+ waitpid &j",
            "waitpid $k",
        ),
    ] {
        let (_out, err, _code) = run(script);
        assert!(err.contains(trace), "{script}: want {trace:?} in {err:?}");
        assert!(!err.contains(raw), "{script}: raw {raw:?} in {err:?}");
    }
}

/// `export_fd` traces the expanded fields before its body answers (here,
/// with no fd to hand off, an error) — the trace fires regardless (task #782).
#[test]
fn export_fd_traces_the_expanded_fields_before_the_body() {
    let (_out, err, code) = run("n=stdin; set -x; export_fd $n");
    assert_ne!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ export_fd stdin"), "stderr={err:?}");
    assert!(!err.contains("export_fd $n"), "stderr={err:?}");
}

/// Expansion failure traces nothing; a grammar failure traces the expanded
/// words (both measured against bash 5.3.20, task #782).
#[test]
fn expansion_failure_traces_nothing_but_grammar_failure_traces() {
    let (_out, err, code) = run("set -u; set -x; shift $unset; builtin echo after");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("unbound variable"), "stderr={err:?}");
    assert!(!err.contains("+ shift"), "stderr={err:?}");
    assert!(!err.contains("+ echo after"), "stderr={err:?}");
    let (_out, err, code) = run("set -x; shift abc; builtin echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("+ shift abc"), "stderr={err:?}");
}

/// Pre-expansion bails trace the raw words (task #782): a bad option, a
/// validation failure and the `local` frame gate all bail before expansion.
#[test]
fn pre_expansion_bails_trace_the_raw_words() {
    for (script, trace) in [
        ("set -x; declare -z x", "+ declare -z x"),
        ("set -x; set -z", "+ set -z"),
        ("v=1; set -x; local x=$v", "+ local x=$v"),
        ("set -x; builtin cd /tmp", "+ cd /tmp"),
    ] {
        let (_out, err, _code) = run(script);
        assert!(err.contains(trace), "{script}: want {trace:?} in {err:?}");
    }
}
