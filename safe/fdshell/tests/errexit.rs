//! bash's errexit gate: `set -e` does not exit for a command "part of any
//! command executed in a `&&` or `||` list except the command following the
//! final `&&` or `||`", and bash applies that exemption to **everything
//! executed inside** a compound sitting in such a position (task #348).
//!
//! Every row here is measured against bash 5.3.9(1) with stdin `/dev/null`,
//! stdout only; the expected values are bash's, and the owner-pinned
//! divergences name their owners (`#556` for the `for`-block-as-
//! loop-condition parse gap pinned in task #491's test) with bash's value
//! beside them. Task **#490**'s rows — the pipeline-stage exemption — moved to
//! bash's value with the arm.

#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::process::Command;
use std::str;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

/// Run `script` with cwd `dir`; stdout, stderr and the exit code come back.
fn run_in(dir: &Path, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
        .stdin(std::process::Stdio::null())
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

fn run(script: &str) -> (String, String, i32) {
    run_in(Path::new("."), script)
}

/// Assert stdout and the exit code of every row, with the script in the
/// failure message (the row is the assertion).
fn assert_rows(rows: &[(&str, &str, i32)]) {
    for (script, stdout, rc) in rows {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (*stdout, *rc),
            "{script}: stderr={err:?}"
        );
    }
}

/// The `for` body runs inside the gate: the body's failure ends the gated part
/// with status 1, the list continues, and the shell does not exit.
#[test]
fn errexit_gate_covers_a_for_body() {
    assert_rows(&[
        // bash: `rc=1` rc 0 (fdshell before the gate: no output, rc 1).
        (
            "set -e; for x in 1; do false; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // The body's own failure is the whole list's status: `||` takes it.
        // bash: `fallback` `rc=0` rc 0.
        (
            "set -e; for x in 1; do false; done || echo fallback; echo rc=$?",
            "fallback\nrc=0\n",
            0,
        ),
        // A `continue` after the failure advances the loop, so the loop ends 0.
        // bash: `after` `rc=0` rc 0.
        (
            "set -e; for x in 1 2; do false; continue; done && echo after; echo rc=$?",
            "after\nrc=0\n",
            0,
        ),
    ]);
}

/// The `while` body is gated too (the `break` leaves the loop with the failing
/// status, the list runs on). bash: `after` `rc=0` rc 0.
#[test]
fn errexit_gate_covers_a_while_body() {
    assert_rows(&[(
        "set -e; while :; do false; break; done && echo after; echo rc=$?",
        "after\nrc=0\n",
        0,
    )]);
}

/// The `until` body is gated. bash: `after` `rc=0` rc 0 (fdshell agreed today
/// through the `until` condition's exemption, pinned so the gate cannot
/// regress it into the loop-body path).
#[test]
fn errexit_gate_covers_an_until_body() {
    assert_rows(&[(
        "set -e; until :; do false; break; done && echo after; echo rc=$?",
        "after\nrc=0\n",
        0,
    )]);
}

/// The arithmetic `for` propagates the gate through its body's own cond list.
/// bash: `rc=1` rc 0.
#[test]
fn errexit_gate_covers_an_arithmetic_for_body() {
    assert_rows(&[(
        "set -e; for ((i=0;i<1;i++)); do false; done && echo after; echo rc=$?",
        "rc=1\n",
        0,
    )]);
}

/// A `{ …; }` group in a gated position is exempt, including a group whose body
/// keeps running after its own failure (`inner` prints, then the list runs on).
#[test]
fn errexit_gate_covers_a_group_body() {
    assert_rows(&[
        // bash: `rc=1` rc 0.
        ("set -e; { false; } && echo after; echo rc=$?", "rc=1\n", 0),
        // bash: `inner` `tail` `rc=0` rc 0 — the body's own statements run on.
        (
            "set -e; { for x in 1; do false; done; echo inner; } && echo tail; echo rc=$?",
            "inner\ntail\nrc=0\n",
            0,
        ),
        // The non-final part is `{ false; }`; the final part never runs.
        // bash: `rc=1` rc 0.
        (
            "set -e; { false; } && { echo a; false; }; echo rc=$?",
            "rc=1\n",
            0,
        ),
    ]);
}

/// An `if` then-body is gated; the *condition* keeps its own, older exemption.
#[test]
fn errexit_gate_covers_an_if_then_body() {
    assert_rows(&[
        // bash: `rc=1` rc 0.
        (
            "set -e; if true; then false; fi && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // A gated loop body that runs an `if` whose then-body fails.
        // bash: `rc=1` rc 0.
        (
            "set -e; for x in 1; do if true; then false; fi; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
    ]);
}

/// The `else` body is gated as well. bash: `rc=1` rc 0.
#[test]
fn errexit_gate_covers_an_if_else_body() {
    assert_rows(&[(
        "set -e; if false; then :; else false; fi && echo after; echo rc=$?",
        "rc=1\n",
        0,
    )]);
}

/// A `case` arm body is gated, in the matching arm and in the arm the word
/// selects after a non-matching one.
#[test]
fn errexit_gate_covers_a_case_arm() {
    assert_rows(&[
        // bash: `rc=1` rc 0.
        (
            "set -e; case 1 in 1) false;; esac && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // bash: `rc=1` rc 0.
        (
            "set -e; case 1 in 2) true;; 1) false;; esac && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // A gated loop body running a failing `case` arm. bash: `rc=1` rc 0.
        (
            "set -e; for x in 1; do case 1 in 1) false;; esac; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
    ]);
}

/// A function-call frame in a gated position is exempt, including a function
/// defined inside a gated loop body.
#[test]
fn errexit_gate_covers_a_function_frame() {
    assert_rows(&[
        // bash: `rc=1` rc 0.
        (
            "set -e; f() { false; }; f && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // The definition runs inside the gated body; its call is the body's
        // failing command. bash: `rc=1` rc 0.
        (
            "set -e; for x in 1; do f() { false; }; f; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
    ]);
}

/// The gate reaches nested compounds: a group in a loop body, a loop in a loop
/// body — the innermost failure is exempt all the same.
#[test]
fn errexit_gate_covers_a_nested_compound() {
    assert_rows(&[
        // bash: `rc=1` rc 0.
        (
            "set -e; for x in 1; do { false; }; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // bash: `rc=1` rc 0.
        (
            "set -e; for x in 1; do for y in 1; do false; done; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
    ]);
}

/// The gate reaches an **inner** AND/OR list: inside a gated body the inner
/// list's final command is exempt as well, because bash's exemption is a
/// property of the execution context, not of one list.
#[test]
fn errexit_gate_covers_a_nested_and_or_list() {
    assert_rows(&[
        // The inner list's failure is data for the body; `inner=1` prints.
        // bash: `inner=1` `after` `rc=0` rc 0.
        (
            "set -e; for x in 1; do false && echo a; echo inner=$?; done && echo after; echo rc=$?",
            "inner=1\nafter\nrc=0\n",
            0,
        ),
        // bash: `rc=1` rc 0.
        (
            "set -e; for x in 1; do true && false; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
    ]);
}

/// A `&`-terminated list never touches the parent's errexit (task #716): every
/// part — the gated ones and the ungated final one — evaluates **inside the
/// forked child**, which exits with the list's own status; the parent continues
/// with the async 0 and never consults `should_exit`. bash measures the same
/// shape (5.3.20 on this host, 2026-12-16: `after`, rc 0 — the child's exit 1 is
/// the job's, visible only through `wait <pid>`).
#[test]
fn errexit_gate_covers_a_backgrounded_list() {
    assert_rows(&[
        // bash: `after` rc 0.
        ("set -e; true && false & echo after; wait", "after\n", 0),
    ]);
}

/// The gate is symmetric: it covers the `||` side as well, including a gated
/// function frame that hands its failure to a `||` fallback.
#[test]
fn errexit_gate_on_the_or_side() {
    assert_rows(&[
        // bash: `after` `rc=0` rc 0.
        (
            "set -e; { false; } || echo after; echo rc=$?",
            "after\nrc=0\n",
            0,
        ),
        // bash: `fallback` `rc=0` rc 0.
        (
            "set -e; f() { false; }; f || echo fallback; echo rc=$?",
            "fallback\nrc=0\n",
            0,
        ),
        // The final `false` follows the final `||`, so the shell exits there:
        // `a` prints, rc 1, `echo rc=$?` never runs. bash: `a` rc 1.
        (
            "set -e; { false; } || { echo a; false; }; echo rc=$?",
            "a\n",
            1,
        ),
    ]);
}

/// A three-part list gates every part but the last: the failing gated part
/// short-circuits the rest, and the list ends with the failing status.
#[test]
fn errexit_gate_in_a_three_part_list() {
    assert_rows(&[
        // bash: `rc=1` rc 0.
        (
            "set -e; { false; } && echo a && echo b; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // `&& echo a` is skipped, `|| echo b` runs. bash: `b` `rc=0` rc 0.
        (
            "set -e; for x in 1; do false; done && echo a || echo b; echo rc=$?",
            "b\nrc=0\n",
            0,
        ),
        // bash: `rc=1` rc 0.
        (
            "set -e; for x in 1; do false; done && echo a && echo b; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // The gated compound fails, so the whole `&&` chain short-circuits.
        // bash: `rc=1` rc 0.
        (
            "set -e; for x in 1; do false; done && for y in 1; do false; done; echo rc=$?",
            "rc=1\n",
            0,
        ),
    ]);
}

/// The exemption suppresses the exit, never the status: every gated row above
/// ends the list with `1`, so `rc=$?` prints 1.
#[test]
fn errexit_gate_keeps_the_failing_status() {
    assert_rows(&[
        (
            "set -e; for x in 1; do false; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        ("set -e; { false; } && echo after; echo rc=$?", "rc=1\n", 0),
        (
            "set -e; case 1 in 1) false;; esac && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        (
            "set -e; if true; then false; fi && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        (
            "set -e; f() { false; }; f && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        (
            "set -e; for ((i=0;i<1;i++)); do false; done && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
    ]);
}

/// The gate ends with the list: the restore is what makes the **next**
/// statement's failure fatal again (the shape of the unit pin
/// `errexit_gate_is_restored_after_the_list`).
#[test]
fn gate_restored_at_the_list_end_exits_on_the_next_statement() {
    assert_rows(&[(
        "set -e; for x in 1; do false; done && echo a; false; echo tail",
        "",
        1,
    )]);
}

/// A compound that is the **final** element of the list, or a compound that is
/// not in a list at all, keeps exiting on its body's failure.
#[test]
fn ungated_compound_still_exits() {
    assert_rows(&[
        // The compound follows the final `&&`: fatal. bash: rc 1, no output.
        (
            "set -e; true && for x in 1; do false; done; echo rc=$?",
            "",
            1,
        ),
        ("set -e; true && { false; }; echo rc=$?", "", 1),
        (
            "set -e; for x in 1; do true && false; done; echo rc=$?",
            "",
            1,
        ),
        // No list at all: the body's failure is the statement's own.
        ("set -e; { false; }; echo tail", "", 1),
        ("set -e; for x in 1; do false; done; echo tail", "", 1),
        ("set -e; case 1 in 1) false;; esac; echo tail", "", 1),
        ("set -e; if true; then false; fi; echo tail", "", 1),
        ("set -e; f() { false; }; f; echo tail", "", 1),
        ("set -e; while :; do false; break; done; echo tail", "", 1),
    ]);
}

/// The shapes that already agreed before the gate stays green, including task
/// #164's `while true; do false && echo a; break; done` and the exempt
/// conditions of `if`/`elif`/`until`.
#[test]
fn existing_errexit_pins_stay_green() {
    assert_rows(&[
        // An exempt condition is not the gate: `if false` leaves status 0.
        (
            "set -e; if false; then :; fi && echo after; echo rc=$?",
            "after\nrc=0\n",
            0,
        ),
        (
            "set -e; if false; then :; elif false; then :; fi && echo after; echo rc=$?",
            "after\nrc=0\n",
            0,
        ),
        // The plain list rules (LESSONS: a skipped `&&` tail needs the `ran` guard).
        ("set -e; false && echo x; echo rc=$?", "rc=1\n", 0),
        // `source` of an empty file succeeds, so the `&&` tail runs.
        (
            "set -e; source /dev/null && echo after; echo rc=$?",
            "after\nrc=0\n",
            0,
        ),
        // The pipeline's **last** stage decides; `false | true` is rc 0.
        ("set -e; false | true; echo after", "after\n", 0),
        // Task #164's shape: the gated inner list's failure is data for the loop.
        (
            "set -e; while true; do false && echo a; break; done; echo after",
            "after\n",
            0,
        ),
        // A plain command in an exempt condition (bash's measured output is the
        // single `rc=0` line).
        ("set -e; if false; then :; fi; echo rc=$?", "rc=0\n", 0),
        // The condition succeeds, so the `until` body never runs: `rc=0` only,
        // measured (no `body` line).
        (
            "set -e; until { true; }; do echo body; break; done; echo rc=$?",
            "rc=0\n",
            0,
        ),
        // A group not in a condition is not exempt: fatal in both.
        ("set -e; { false; }; echo rc=$?", "", 1),
        // The `&&` gate reaches the whole `if`, so the condition's compound is covered
        // from outside (this row agreed only from task #348 on).
        (
            "set -e; if for x in 1; do false; done; then :; fi && echo after; echo rc=$?",
            "after\nrc=0\n",
            0,
        ),
    ]);
}

/// A gated compound whose **redirection** cannot open its target: the failing
/// open is the compound's status (rc 1, task #179), the gate exempts it, and
/// the list runs on — `rc=1` at rc 0, bash's value. The ungated rows show the
/// gate deciding: without `set -e` the shell runs on at rc 0, and with it
/// errexit fires and `echo rc=$?` never runs (bash's rc 1, the row agreeing by
/// the gate, not by an abort).
#[test]
fn a_gated_compound_with_an_unopenable_redirect_keeps_its_owner() {
    let dir = scratch("errexit-redirect");
    for (script, out, rc) in [
        (
            "set -e; for x in 1; do true; done > nodir/x && echo after; echo rc=$?",
            "rc=1\n",
            0,
        ),
        // The errexit-free control row: the shell runs on at rc 0.
        (
            "for x in 1; do true; done > nodir/x; echo tail",
            "tail\n",
            0,
        ),
        // The ungated twin: errexit fires on the command's status (bash rc 1,
        // no output).
        (
            "set -e; for x in 1; do true; done > nodir/x; echo rc=$?",
            "",
            1,
        ),
    ] {
        let (o, err, code) = run_in(&dir, script);
        assert_eq!((o.as_str(), code), (out, rc), "{script}: stderr={err:?}");
    }
}

/// A failing command in a **non-final pipeline stage** is exempt ("any command in
/// a pipeline but the last"), and the exemption is the stage's own fork: the failing
/// command kills the *stage* — whose loop stops right there — while the shell only
/// ever sees the **last** stage's status, so it runs on at 0. Task **#490** closed
/// the gap for a statement that *starts* with a keyword block (`for … done | cat`)
/// by letting the pipeline parser have the line; every row here is bash's value.
#[test]
fn a_failing_command_in_a_nonfinal_stage_exempts_the_shell() {
    assert_rows(&[
        (
            "set -e; for x in 1; do false; done | cat; echo rc=$?",
            "rc=0\n",
            0,
        ),
        // The stage's own last-command status is exempt the same way.
        (
            "set -e; for x in 1; do false; done | cat >/dev/null; echo rc=$?",
            "rc=0\n",
            0,
        ),
        // The failing command ends the stage's own loop: no `ran-1`, no `ran-2` —
        // inside a forked stage the errexit decision stays live, no gate is set.
        (
            "set -e; for x in 1 2; do false; echo ran-$x; done | cat; echo rc=$?",
            "rc=0\n",
            0,
        ),
    ]);

    // The plumbing rows, bash's values: the block really runs in the stage's fork, so
    // what it prints travels down the pipe — `wc` counts the line it receives, and the
    // tail stage's redirect owns the file that `cat` reads back (nothing of the block's
    // own output is printed direct).
    let dir = scratch("errexit-stage-redirect");
    for (script, out, rc) in [
        ("set -e; for x in 1; do echo HI; done | wc -c", "3\n", 0),
        (
            "set -e; for x in 1; do echo B; done | cat > f; cat f",
            "B\n",
            0,
        ),
    ] {
        let (o, err, code) = run_in(&dir, script);
        assert_eq!((o.as_str(), code), (out, rc), "{script}: stderr={err:?}");
    }
}

/// The gate spans a **joined** list (task #492): POSIX #2.9's AND-IF/OR-IF
/// terminator makes the newline behind the operator part of the operator token, so
/// the short circuit, the errexit exemption and the list's status all reach the
/// next physical line. Measured 2026-10-30 against bash 5.3.9 (`bash -c`, stdin
/// `/dev/null`); every row here is bash's value.
#[test]
fn the_gate_spans_a_joined_list() {
    assert_rows(&[
        // The gated `false` short-circuits the joined list, so `echo b` never
        // runs, and its failing status never triggers the exit: `tail` prints.
        ("set -e; false &&\necho b\necho tail", "tail\n", 0),
        // The `||` side, same shape: `true ||` short-circuits, `echo b` is skipped.
        ("set -e; true ||\necho b\necho tail", "tail\n", 0),
        // The list ends with the failing status of the command that decided it, so
        // the next statement reports `rc=1` and the shell runs on at rc 0.
        ("false &&\necho b\necho rc=$?", "rc=1\n", 0),
    ]);
}

/// bash's condition clause ("part of the test following the `if` or `elif` reserved
/// words", "part of the command list immediately following a `while` or `until`
/// keyword") covers **everything executed inside** the test, so it reaches a compound
/// written there: the condition exemption is the execution-context flag (task #348's
/// mechanism) wrapped around the condition's run (task #491). Every row is bash's
/// value, measured 2026-11-11/12. The last one is a `for` block in a **loop**
/// condition: it only parses since the clause-keyword search answers the keyword at
/// the builder's own level — the nested `for`'s `do` belongs to the nested block
/// (`parse/semi/preceded.rs`, chore #544 / task **#556`) — and the row then needs the
/// exemption like every other compound written in a condition.
#[test]
fn the_condition_exemption_reaches_a_compound_written_in_it() {
    assert_rows(&[
        (
            "set -e; if { false; }; then echo yes; fi; echo rc=$?",
            "rc=0\n",
            0,
        ),
        (
            "set -e; if for x in 1; do false; done; then echo yes; fi; echo rc=$?",
            "rc=0\n",
            0,
        ),
        (
            "set -e; if case 1 in 1) false;; esac; then echo yes; fi; echo rc=$?",
            "rc=0\n",
            0,
        ),
        (
            "set -e; if { false; }; then :; elif { false; }; then :; fi; echo rc=$?",
            "rc=0\n",
            0,
        ),
        (
            "set -e; while { false; }; do echo body; break; done; echo rc=$?",
            "rc=0\n",
            0,
        ),
        (
            "set -e; if for x in 1; do true && false; done; then echo yes; fi; echo rc=$?",
            "rc=0\n",
            0,
        ),
        // The `for` block in a loop condition runs as the test, so its failing
        // `false` is exempt and the loop exits 0 (bash, re-measured 2026-11-12).
        (
            "set -e; while for x in 1; do false; done; do :; done; echo rc=$?",
            "rc=0\n",
            0,
        ),
    ]);
}

/// `!` inverts the status, so errexit never fires for a negated command
/// (task #96): bash does not exit for a command whose status `!` inverts,
/// even when the inner status was failing — `set -e; ! true; echo survived`
/// survives, and the negation (not the gate) decides `$?`.
#[test]
fn errexit_is_gated_for_a_negated_command() {
    assert_rows(&[
        ("set -e; ! true; echo survived", "survived\n", 0),
        ("set -e; ! true; echo rc=$?", "rc=1\n", 0),
        ("set -e; ! false; echo rc=$?", "rc=0\n", 0),
        // A negated pipeline is gated whole: the inner failure is exempt.
        ("set -e; ! true | false; echo rc=$?", "rc=0\n", 0),
        // An even run negates nothing, so the gate does not apply: the
        // plain failure is fatal again (bash).
        ("set -e; ! ! true; echo rc=$?", "rc=0\n", 0),
        ("set -e; ! ! false; echo after", "", 1),
    ]);
}
