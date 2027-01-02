#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> std::process::Output {
    Command::new(BIN).args(["-c", script]).output().unwrap()
}

/// `wait $!` reaps the backgrounded child and returns its exit code.
#[test]
fn wait_by_pid_returns_child_exit_code() {
    let out = run("builtin false &>&j; wait $!; builtin echo exit=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("exit=1"),
        "expected exit=1, stdout={stdout} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// `wait $!` on a successful child returns 0.
#[test]
fn wait_by_pid_success() {
    let out = run("builtin true &>&j; wait $!; builtin echo exit=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("exit=0"),
        "expected exit=0, stdout={stdout} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// `wait` with no args reaps every background task; the last status wins.
#[test]
fn wait_no_args_reaps_all() {
    let out = run("builtin true &>&j; builtin true &>&k; wait; builtin echo exit=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("exit=0"),
        "expected exit=0, stdout={stdout} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// `wait 999999` (a pid with no matching task) is a clean error (exit 1).
#[test]
fn wait_unknown_pid_errors() {
    let out = run("wait 999999");
    assert_eq!(out.status.code(), Some(1));
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(err.contains("not found"), "stderr={err}");
}

/// `wait abc` (a non-numeric arg) is a clean error (exit 1).
#[test]
fn wait_non_numeric_bad_pid() {
    let out = run("wait abc");
    assert_eq!(out.status.code(), Some(1));
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(err.contains("pid"), "stderr={err}");
}

/// `builtin wait` is accepted (the builtin-validation path allows it).
#[test]
fn builtin_wait_accepted() {
    let out = run("builtin true &>&j; builtin wait $!; builtin echo exit=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("exit=0"),
        "expected exit=0, stdout={stdout} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
}

/// `wait readable` opens a `wait` block (pattern keyword lookahead), so a
/// bare `wait readable` with no `done` is a parse error, not the builtin.
#[test]
fn wait_pattern_keyword_is_block_not_builtin() {
    let out = run("wait readable");
    assert_ne!(out.status.code(), Some(0));
}

/// Review F1 (task #232): a `wait` written after `&&` / `||` is still the
/// POSIX builtin — the segment scanner's mid-run block span is gated on the
/// shared scorer, which scores this `wait` `0` (no pattern keyword behind it).
/// So the run keeps its `;` split, the builtin reaps the task, its status is
/// the chain's status, and the statements written after the `;` run. Ungated,
/// the builtin took a block span and swallowed them (no output, rc 0).
/// Measured against bash (`builtin` is fdshell's own validation form, so only
/// the shapes are bash-comparable: `true && wait; echo tail` → `tail` rc 0).
#[test]
fn builtin_wait_after_a_cond_operator_stays_the_builtin() {
    let out = run("builtin true &>&j; true && wait; builtin echo tail");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "tail\n");
    assert_eq!(str::from_utf8(&out.stderr).unwrap(), "");
    // POSIX (measured against bash): `wait` with no operands returns 0, whatever
    // the reaped jobs' statuses were — task #326 moved fdshell to that rule.
    let out = run("builtin false &>&j; true && wait; builtin echo tail=$?");
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "tail=0\n");
    // A skipped chain never runs it, and the tail of the run still runs.
    let out = run("builtin true &>&j; false && wait; builtin echo tail");
    assert_eq!(
        (str::from_utf8(&out.stdout).unwrap(), out.status.code()),
        ("tail\n", Some(0))
    );
    let out = run("builtin true &>&j; true && echo x && wait; builtin echo tail");
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "x\ntail\n");
}

/// The `waitpid` dispatch arm is the intercept: it reaps through the shell's own job
/// table, so an empty operand list is allowed and the last status becomes 0. Without
/// the arm, `waitpid` runs the forked builtin, which answers "no PIDs specified" with
/// status 1 — the difference this pins (task #584's mutation gate).
#[test]
fn builtin_waitpid_with_no_operands_is_the_intercept() {
    let out = run("waitpid; builtin echo tail=$?");
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "tail=0\n");
    assert_eq!(str::from_utf8(&out.stderr).unwrap(), "");
    assert_eq!(out.status.code(), Some(0));
}

/// The `waitpid` arm **records** the status it reaped, on the way to its `Ok(true)`:
/// the array of the last pipeline — bash's `PIPESTATUS` name, task #652 — shows the
/// reaped child's exit code on the next statement. Without the record the status
/// stays the launch command's 0, which is what the mutant answers.
#[test]
fn waitpid_records_the_reaped_status_for_the_array() {
    let out = run("builtin false &>&j; waitpid &j; printf \"[%s]\" \"${PIPESTATUS[@]}\"");
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "[1]");
    assert_eq!(out.status.code(), Some(0));
    let out = run("builtin true &>&j; waitpid &j; printf \"[%s]\" \"${PIPESTATUS[@]}\"");
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "[0]");
    assert_eq!(out.status.code(), Some(0));
}

/// A nameless `&` job fires a `finished` arm (task #351): the block reaps the
/// job with `$?` preloaded from it (the arm's `test $? -eq 1` passes → rc=0),
/// and the tail `wait $!` misses — the block already reaped the job, so the
/// builtin errors "not found" and the script ends at its rc 1 (a failing
/// statement aborts the run, so the missed wait is the script's last word).
/// `%wr` stays open, keeping `%rd` unready: only the anon entry can fire.
/// Hermetic — the poll blocks, no wall-clock.
#[test]
fn a_nameless_job_fires_a_finished_arm_and_the_block_reaps_it() {
    let out = run("builtin pipe %>%rd %>%wr\n\
         builtin false &\n\
         wait\n\
         \x20   finished %rd) builtin test $? -eq 1 ;;\n\
         done\n\
         builtin echo rc=$?\n\
         wait $!");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert!(
        stdout.contains("rc=0"),
        "expected rc=0, stdout={stdout:?} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
    let err = str::from_utf8(&out.stderr).unwrap();
    assert!(err.contains("not found"), "stderr={err}");
    assert_eq!(out.status.code(), Some(1));
}

/// A `break` in a `wait` arm body exits the enclosing loop, but only when
/// the arm finalizes in the *next* round (task #49's async reap, task #50):
/// round 1 dispatches (i=1), round 2 finalizes and the break takes effect
/// (i=2) — not i=5 (the bound, pre-fix) and not i=1.
#[test]
fn break_in_a_wait_arm_exits_the_enclosing_loop() {
    let out = run("builtin pipe %>%rd %>%wr\n\
          builtin echo ping >%wr\n\
          i=0; while [ $i -lt 5 ]; do i=$((i+1)); wait\n\
          \x20   readable %rd) break ;;\n\
          done; done\n\
          builtin echo done=$i");
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={:?}",
        str::from_utf8(&out.stderr)
    );
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "done=2\n");
}

/// A `continue` in a `wait` arm body advances the enclosing loop: the loop
/// runs to its bound (i=5) instead of breaking on the first finalization.
#[test]
fn continue_in_a_wait_arm_advances_the_enclosing_loop() {
    let out = run("builtin pipe %>%rd %>%wr\n\
          builtin echo ping >%wr\n\
          i=0; while [ $i -lt 5 ]; do i=$((i+1)); wait\n\
          \x20   readable %rd) continue ;;\n\
          done; done\n\
          builtin echo done=$i");
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={:?}",
        str::from_utf8(&out.stderr)
    );
    assert_eq!(str::from_utf8(&out.stdout).unwrap(), "done=5\n");
}

/// The event-case bound shape at script level (the README's recipe, D-655-5): a decorator
/// that answers on the pipe and then *stays alive* holding it — a synchronous capture would
/// sit on that holder (the row in `tests/cmd_subst.rs` pins the gate) — is answered by its
/// own arm, and the next round is answered by the `after N` arm while round 1's arm is
/// still running, so the shell never sits. Dispatch is async (task #49): round 1's arm
/// outlives its round and its pidfd finalizes it in round 3; the `after` arm fires in
/// round 2 because %rd is excluded while its arm child is live. The arms themselves are
/// pinned in `src/wait/tests.rs`
/// (`live_arm_excludes_its_fd_and_after_fires_while_it_runs`,
/// `ready_fd_arm_suppresses_after`); what is new here is the end-to-end shape over a real
/// pipe, bounded by the decorator's own `sleep` and reaped by `wait $!` (no wall-clock
/// assertion).
#[test]
fn an_answered_decorator_that_wont_close_is_answered_by_the_after_arm() {
    let out = run("builtin pipe %>%rd %>%wr\n\
         sh -c 'echo ping; sleep 0.6; echo LATE' >&%wr &>&job\n\
         wait\n\
         \x20   readable %rd) read -u %? LINE; echo \"round1 got $LINE\"; sleep 0.4 ;;\n\
         \x20   after 200) echo round1 nothing ;;\n\
         done\n\
         wait\n\
         \x20   readable %rd) read -u %? LINE; echo \"round2 got $LINE\" ;;\n\
         \x20   after 200) echo round2 after-arm ;;\n\
         done\n\
         wait\n\
         \x20   readable %rd) read -u %? LINE; echo \"round3 got $LINE\" ;;\n\
         \x20   after 5000) echo round3 after ;;\n\
         done\n\
         wait $!\n\
         echo reaped=$?");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert_eq!(
        stdout,
        "round1 got ping\nround2 after-arm\nreaped=0\n",
        "stdout={stdout:?} stderr={:?}",
        str::from_utf8(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(0));
}
