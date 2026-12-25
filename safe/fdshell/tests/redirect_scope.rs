#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;
use testutil::{Scratch, scratch};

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

/// Run with every fd in `fds` **closed from the start**: `sh` closes them before
/// `exec`-ing fdshell, so the fd table the child sees — and therefore which fd a
/// redirect's saved copy lands on — is deterministic whatever the harness
/// inherited.
///
/// LESSONS: "A pin that asserts "the parent's fd N is closed" must close it in the child's start state (task #276)"
fn run_fds_closed(fds: &[u32], script: &str) -> (String, String, i32) {
    let mut cmd = String::new();
    for fd in fds {
        cmd.push_str(&format!("exec {fd}>&-; "));
    }
    cmd.push_str(r#"exec "$0" -c "$1""#);
    let output = Command::new("sh")
        .args(["-c", &cmd, BIN, script])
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

/// Run with **every inherited fd above 2 closed** before the spawn, so fdshell's own
/// allocation is deterministic whatever the harness leaked — the unbounded form of
/// [`run_fds_closed`], which closes a fixed list and so only pins the state of the fds
/// it names. Mirrors `tests/procsub.rs::run_clobber_scratch` (task #740).
///
/// LESSONS: "A pin that asserts "the parent's fd N is closed" must close it in the child's start state (task #276)"
fn run_fds_above_two_closed(script: &str) -> (String, String, i32) {
    let output = Command::new("sh")
        .args([
            "-c",
            "for f in /proc/self/fd/*; do n=${f##*/}; [ \"$n\" -gt 2 ] && eval \"exec $n>&-\"; done; exec \"$0\" -c \"$1\"",
            BIN,
            script,
        ])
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

/// A pid + counter scratch dir `fdshell-scope-<tag>-<pid>-<counter>`;
/// returns the path of a `.txt` file in it plus the guard — bind both.
fn temp_path(tag: &str) -> (String, Scratch) {
    let guard = scratch(&format!("scope-{tag}"));
    (
        guard
            .join(format!("{tag}.txt"))
            .to_str()
            .unwrap()
            .to_string(),
        guard,
    )
}

/// Read the redirect target and remove it.
fn body(path: &str) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let _ = std::fs::remove_file(path);
    text
}

fn write_file(path: &str, text: &str) {
    std::fs::write(path, text).unwrap();
}

/// POSIX #2.4: a redirection belongs to the simple command, and a function call
/// is a simple command. `f`'s stdout goes to the file, and the shell's stdout is
/// back for the next command.
#[test]
fn function_write_redirect_applies_and_is_scoped() {
    let (a, _sa) = temp_path("fn_write_a");
    let (b, _sb) = temp_path("fn_write_b");
    let (out, err, code) = run(&format!(
        "f(){{ echo in-f; }}; f > {a}; echo after > {b}; echo A=[$(cat {a})] B=[$(cat {b})]"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "A=[in-f] B=[after]\n", "stdout={out:?}");
}

/// The parent-side scope's simplest `> a 2>&1` (task #183; bash 5.3.20 measured
/// 2026-12-08, stdout and stderr piped to files): the call's output lands in the
/// file, both terminals stay silent, rc 0. It is the parent-side twin of
/// `tests/redirect.rs::stderr_dup_after_a_write_redirect_lands_on_the_file`,
/// which needs a second stream to be observable; here fd 1 is already the file at
/// the `2>&1`'s turn, so the row is not observable on its own and guards the
/// simplest shape — the lookup's killers are the pins in `tests/redirect.rs`.
#[test]
fn function_write_and_dup_redirect_lands_on_the_file() {
    let (a, _sa) = temp_path("fn_write_dup");
    let (out, err, code) = run(&format!("f(){{ echo in-f; }}; f > {a} 2>&1"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "", "stdout={out:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(body(&a), "in-f\n");
}

/// `f < in` feeds the function body's stdin; the shell's stdin is untouched.
#[test]
fn function_stdin_redirect_applies() {
    let (in_path, _sinpath) = temp_path("fn_read_in");
    write_file(&in_path, "hello\n");
    let (out, err, code) = run(&format!(
        "f(){{ read v; echo \"[in-f $v]\"; }}; f < {in_path}; echo after"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[in-f hello]\nafter\n", "stdout={out:?}");
}

/// `f <<EOF` puts the here-doc body on the function body's stdin.
#[test]
fn function_heredoc_applies() {
    let (out, err, code) = run("f(){ cat; echo body; }; f <<EOF\nX\nEOF");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "X\nbody\n", "stdout={out:?}");
}

/// Two redirections on one call: the last to fd 1 wins, and the earlier target
/// was still opened/truncated.
#[test]
fn function_redirect_is_last_wins() {
    let (a, _sa) = temp_path("fn_last_a");
    let (b, _sb) = temp_path("fn_last_b");
    let (out, err, code) = run(&format!("f(){{ echo hi; }}; f > {a} > {b}"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(body(&a), "");
    assert_eq!(body(&b), "hi\n");
}

/// A nested call inherits the outer scope, and restore of the outer scope puts
/// the shell's fd 1 back so the next command writes to stdout.
#[test]
fn nested_function_redirect_restores_the_outer_first() {
    let (a, _sa) = temp_path("nested_a");
    let (b, _sb) = temp_path("nested_b");
    let (out, err, code) = run(&format!(
        "f(){{ g(){{ echo g; }}; g; echo f; }}; f > {a}; echo after > {b}"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(body(&a), "g\nf\n");
    assert_eq!(body(&b), "after\n");
}

/// `cd` is in-process: its redirect is applied by the scope (the file is created
/// in the pre-`cd` directory), and the `cd` itself persists.
#[test]
fn cd_redirect_applies_and_is_scoped() {
    let (a, _sa) = temp_path("cd_a");
    let (out, err, code) = run(&format!("cd /tmp > {a}; pwd; echo after"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "/tmp\nafter\n", "stdout={out:?}");
}

/// The only in-process-builtin row with a `2>&1` after the write def (task #183;
/// bash 5.3.20 measured 2026-12-08: `a` empty, `pwd` answers `/tmp`, rc 0). What
/// it pins is the first def's side effect — the target is **created**, empty, even
/// though the builtin writes nothing — plus the `cd` persisting past the scope.
/// The dup source itself is not observable here, so the lookup's killers are the
/// pins in `tests/redirect.rs`.
#[test]
fn cd_write_and_dup_redirect_lands_and_the_cd_persists() {
    let (a, _sa) = temp_path("cd_write_dup");
    let (out, err, code) = run(&format!("cd /tmp > {a} 2>&1; pwd"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "/tmp\n", "stdout={out:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(
        body(&a),
        "",
        "the builtin writes nothing; the file is created empty"
    );
}

/// The scope restores **both** fds after a write def plus a dup source (task
/// #183; bash 5.3.20 measured 2026-12-08): the call's output is in the file and
/// the next statement's `after` is on stdout, rc 0. Integration twin of the unit
/// pin `redirect/scope/tests.rs::interleaved_scope_restores_both_fds_after_a_dup`;
/// a scope that leaves fd 1 (or fd 2) on the file prints `after` into the file.
#[test]
fn the_scope_restores_both_fds_after_a_write_and_dup() {
    let (a, _sa) = temp_path("restore_after_dup");
    let (out, err, code) = run(&format!("f(){{ echo in-f; }}; f > {a} 2>&1; echo after"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n", "the shell's stdout is back, stdout={out:?}");
    assert!(err.is_empty(), "stderr={err:?}");
    assert_eq!(body(&a), "in-f\n");
}

/// `eval` runs in the shell, so its redirect reaches the evaluated command.
#[test]
fn eval_redirect_applies() {
    let (a, _sa) = temp_path("eval_a");
    let (out, err, code) = run(&format!("eval echo hi > {a}"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(body(&a), "hi\n");
}

/// `source` runs the file in the shell, so the redirect applies to it.
#[test]
fn source_redirect_applies() {
    let (src, _ssrc) = temp_path("eval_src");
    let (a, _sa) = temp_path("source_a");
    write_file(&src, "echo sourced\n");
    let (out, err, code) = run(&format!("source {src} > {a}"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(body(&a), "sourced\n");
}

/// `: ` applies each redirect form (the task #152 pins): a write target is
/// created empty, a read target is consumed and discarded, an error redirect
/// opens the file with nothing written to it.
#[test]
fn colon_applies_redirect() {
    let (a, _sa) = temp_path("colon_write");
    let (in_path, _sinpath) = temp_path("colon_read");
    let (e, _se) = temp_path("colon_err");
    write_file(&in_path, "hello\n");
    let (out, err, code) = run(&format!(": > {a}; : < {in_path}; : 2> {e}; echo done"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "done\n", "stdout={out:?}");
    assert_eq!(body(&a), "");
    assert_eq!(body(&e), "");
    assert_eq!(
        body(&in_path),
        "hello\n",
        "a read redirect does not consume the file"
    );
}

/// `shift` is in-process, so its redirect is applied by the scope: `a` is
/// created and empty. Measured on bash 5.3.9, `bash -c 'shift > /tmp/s1; echo
/// rc=$?'` creates the empty file and prints `rc=1` — bash fails a `shift` with
/// no arguments. fdshell runs the empty shift successfully, so rc 0 is pinned;
/// the rc divergence is accepted and documented in README.
#[test]
fn shift_applies_redirect() {
    let (a, _sa) = temp_path("shift_a");
    let (out, err, code) = run(&format!("shift > {a}"));
    assert_eq!(
        code, 0,
        "fdshell runs the empty shift at rc 0, bash at rc 1; stderr={err:?}"
    );
    assert_eq!(out, "");
    assert_eq!(body(&a), "");
}

/// `local` inside a function: the redirect applies for the command, `local`
/// itself has no output, and stdout is back for the next command.
#[test]
fn local_applies_redirect_inside_a_function() {
    let (a, _sa) = temp_path("local_a");
    let (out, err, code) = run(&format!("f(){{ local x=1 > {a}; echo after; }}; f"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n", "stdout={out:?}");
    assert_eq!(body(&a), "");
}

/// `times` prints through the scope's redirected fd 1; its exact format is
/// fdshell's own, so only the fact that output reached the file is pinned.
#[test]
fn times_redirect_writes_to_the_file() {
    let (a, _sa) = temp_path("times_a");
    let (out, err, code) = run(&format!("times > {a}"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert!(!body(&a).is_empty(), "times output must reach the file");
}

/// A forked external under `timeout` inherits the redirection of the command.
#[test]
fn timeout_redirect_reaches_the_child() {
    let (a, _sa) = temp_path("timeout_a");
    let (out, err, code) = run(&format!("timeout 1 echo hi > {a}"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(body(&a), "hi\n");
}

/// `exec > file` has no command to run, so the redirect stays: the shell's fd 1
/// is the file for the rest of the script (a scoped restore does not undo it).
#[test]
fn exec_redirect_stays_permanent() {
    let (a, _sa) = temp_path("exec_permanent");
    let (out, err, code) = run(&format!("exec > {a}; echo after"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(body(&a), "after\n");
}

/// `exec > file` inside a function body is scoped to the call: after the call
/// the shell's fd 1 is back, so the next command's redirect writes to its file.
#[test]
fn exec_inside_function_restores_at_call_end() {
    let (a, _sa) = temp_path("exec_in_fn_a");
    let (b, _sb) = temp_path("exec_in_fn_b");
    let (out, err, code) = run(&format!("f(){{ exec > {a}; }}; f; echo after > {b}"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(body(&a), "");
    assert_eq!(body(&b), "after\n");
}

/// A `N>&-` target is closed for the duration of the call and reopened at the
/// restore: fd 3 is closed inside `f` and usable again after it.
#[test]
fn closed_fd_redirect_is_restored_after_the_call() {
    let (in_path, _sinpath) = temp_path("closed_in");
    let (a, _sa) = temp_path("closed_a");
    write_file(&in_path, "hello\n");
    let (out, err, code) = run(&format!(
        "exec 3< {in_path}; f(){{ echo x; }}; f > {a} 3>&-; cat <&3; echo after"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hello\nafter\n", "stdout={out:?}");
    assert_eq!(body(&a), "x\n");
}

/// The rule, measured on bash 5.3.9 (2026-11-20): a body that closes a descriptor
/// the script never had is **silent**. With every fd the shell allocates for itself
/// floored at `MIN_SHELL_FD`, fd 6 is such a fd — the saved copy of stdout sits
/// nowhere near it — so the close is the whole story: it succeeds at rc 0, the body's
/// output reaches the target, and the run continues (`echo after` prints). The unit
/// arm is `redirect/tests.rs::close_of_a_never_opened_fd_is_silent`; the floor twin
/// is `body_that_closes_the_saved_copy_above_the_floor_fails_the_restore` (a fd the
/// script *can* name at the floor), and the parent-level mechanism pin is
/// `run/parent/tests.rs::body_that_closes_the_saved_copy_fails_the_command`. fd 6 is
/// closed in the child's start state so the fd table is deterministic whatever the
/// harness inherited (LESSONS, task #276).
#[test]
fn a_body_that_closes_a_never_opened_fd_is_silent() {
    let (a, _sa) = temp_path("lost_save_a");
    let (out, err, code) = run_fds_closed(
        &[6],
        &format!("f(){{ echo ok; exec 6>&-; }}; f > {a}; echo after"),
    );
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("after\n", "", 0),
        "bash is silent at rc 0 and continues to the next command"
    );
    assert_eq!(body(&a), "ok\n", "the body ran under the redirection");

    let (b, _sb) = temp_path("lost_save_b");
    let (out, err, code) = run_fds_closed(&[6], &format!("f(){{ echo ok; exec 6>&-; }}; f > {b}"));
    assert_eq!(
        (out.as_str(), err.as_str(), code),
        ("", "", 0),
        "the call succeeds; stderr={err:?}"
    );
    assert_eq!(body(&b), "ok\n", "the body ran under the redirection");
}

/// The `exec` arm of the same rule (the reported bug): every shape the task names —
/// `>&-`, `<&-`, the double close, `set -e`, a special builtin, `eval` — is silent at
/// rc 0 on bash 5.3.9 (2026-11-20). POSIX's special-builtin *abort* needs an error to
/// abort on, and there is none, so `set -e` and the special builtin change nothing;
/// `set -o posix` itself is task **#631**. Each script's close targets fd 4, closed in
/// the child's start state so the fd table is deterministic (LESSONS, task #276).
#[test]
fn closing_a_never_opened_fd_is_silent() {
    for script in [
        "exec 4>&-; echo rc=$?",
        "exec 4<&-; echo rc=$?",
        "exec 4>&-; exec 4>&-; echo rc=$?",
        "set -e; exec 4>&-; echo rc=$?",
        ". /dev/null 4>&-; echo rc=$?",
        "eval \"exec 4<&-\"; echo rc=$?",
    ] {
        let (out, err, code) = run_fds_closed(&[4], script);
        assert_eq!(
            (out.as_str(), err.as_str(), code),
            ("rc=0\n", "", 0),
            "{script}: bash prints its own `rc=0` and says nothing else"
        );
    }
}

/// The control that keeps the close arm real: closing a descriptor the script **did**
/// open is a real close — silent on bash, which is the same silence as the rule above
/// for the opposite reason — so it is the *next* command that fails on the fd that is
/// really gone. bash 5.3.9 gives `rc=1` for `cat <&3` and rc 0 for the run, with its own
/// message; fdshell's report shape for that failure is pinned by
/// `tests/fddup.rs::close_redirect_closes_fd_in_shell`. What is pinned here is that the
/// close itself is not the report: the run continues and the status chain is bash's.
#[test]
fn a_close_of_an_opened_fd_lands_and_the_next_command_reports() {
    let (out, err, code) = run("exec 3< /dev/null; exec 3>&-; cat <&3; echo rc=$?");
    assert_eq!(
        (out.as_str(), code),
        ("rc=1\n", 0),
        "the `cat` fails on the closed fd, the run continues: stderr={err:?}"
    );
    assert!(
        !err.is_empty() && !err.contains("failed to close redirection target fd 3"),
        "the close of a live fd succeeded, so the report belongs to the `cat`: stderr={err:?}"
    );
}

/// The floor seen from a script: with every inherited fd above 2 closed in the child's
/// start state, `f > a` spends fd 10 on the target's fresh open, fd 11 on the resolved
/// source clone and fd **12** on the saved copy of stdout (strace: `fcntl(4,
/// F_DUPFD_CLOEXEC, 10) = 10`, `fcntl(10, F_DUPFD_CLOEXEC, 10) = 11`, `fcntl(1,
/// F_DUPFD_CLOEXEC, 10) = 12`). Closing fd 6 — below the floor — cannot reach any of
/// them (`a_body_that_closes_a_never_opened_fd_is_silent`); closing fd 12 closes the
/// copy the parent's restore needs, so the close itself succeeds, the restore fails
/// with the two-context report (**no** `failed to close redirection target fd N`
/// middle frame) and the run ends at rc 1. bash 5.3.9 keeps its own bookkeeping
/// above the script-visible range too: rc 0, no message, and the `echo`'s `rc=0`
/// lands on stdout.
///
/// The row pins fdshell's **own** allocation, so the floor must be deterministic
/// whatever the harness held: any inherited fd ≥ 10 occupies it and shifts every
/// allocation above, and `12>&-` then misses the saved copy — the restore succeeds and
/// the run ends rc 0. Hence [`run_fds_above_two_closed`] rather than the fixed
/// `3-9` list: cargo-mutants' jobserver pipe lands at ≥ 10 and broke that list
/// (task #786).
#[test]
fn body_that_closes_the_saved_copy_above_the_floor_fails_the_restore() {
    let (a, _sa) = temp_path("floor_save_a");
    let (out, err, code) =
        run_fds_above_two_closed(&format!("f(){{ exec 12>&-; }}; f > {a}; echo rc=$?"));
    assert_eq!(code, 1, "the restore failure ends the run: stderr={err:?}");
    assert_eq!(out, "", "the `echo` never ran");
    assert_eq!(body(&a), "", "the body wrote nothing under the redirection");
    assert!(
        err.contains("redirection failed") && err.contains("Bad file descriptor"),
        "the restore's report: stderr={err:?}"
    );
    assert!(
        !err.contains("failed to close redirection target"),
        "fd 12 was the copy: the close succeeded, its loss is the restore's problem: stderr={err:?}"
    );
}

/// A failing redirection open fails the command before its handler runs: the
/// `cd` does not happen. Bash reports the failure, the command lands at rc 1,
/// and `pwd` prints the unchanged cwd (task #179, bash parity).
#[test]
fn failing_redirect_open_fails_the_command_before_the_handler() {
    let (out, err, code) = run("cd /tmp > /nope-dir-x/f; pwd");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("redirection failed"), "stderr={err:?}");
    assert_ne!(
        out.as_str(),
        "/tmp\n",
        "the cd did not happen: stdout={out:?}"
    );
    assert!(
        !out.is_empty(),
        "pwd printed the unchanged cwd: stdout={out:?}"
    );
}

/// The same for a function call: the open failure fails the call, the body
/// never runs, and the shell continues (task #179, bash parity).
#[test]
fn failing_redirect_open_skips_the_function_body() {
    let (out, err, code) = run("f(){ echo x; }; f > /nope-dir-x/f; echo after");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n", "the body was skipped: stdout={out:?}");
    assert!(err.contains("redirection failed"), "stderr={err:?}");
}

/// A handler that returns a non-zero status is a success path, so the scope
/// restores: fd 1 is back for the next command, and the `return` status
/// survives the call.
#[test]
fn scoped_restore_survives_a_nonzero_handler_status() {
    let (a, _sa) = temp_path("nonzero_a");
    let (out, err, code) = run(&format!(
        "f(){{ return 3; }}; f > {a}; echo after; f > {a}; true"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n", "stdout={out:?}");
}
#[test]
fn capture_on_in_process_builtin_stays_rejected() {
    let (a, _sa) = temp_path("capture_reject");
    let (out, err, code) = run(&format!("read %>%x > {a}"));
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert!(err.contains("captures are not supported"), "stderr={err:?}");
}

/// A function call forks, so its capture and its redirect both work.
#[test]
fn capture_on_function_call_is_accepted() {
    let (a, _sa) = temp_path("capture_call");
    let (out, err, code) = run(&format!("f(){{ echo x; }}; f %>%x > {a}"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(body(&a), "x\n");
}

/// POSIX #2.2 + #2.4: a clobber redirect applies to the function call (and
/// bypasses `noclobber`), and the scope restore puts the shell's stdout back so
/// the next command writes to its own target. bash 5.3.9 measures `q1` = `in`,
/// `q2` = `after`.
#[test]
fn clobber_applies_to_the_call_and_the_scope_restores() {
    let (q1, _sq1) = temp_path("clobber_call_q1");
    let (q2, _sq2) = temp_path("clobber_call_q2");
    std::fs::write(&q1, b"old1\n").unwrap();
    std::fs::write(&q2, b"old2\n").unwrap();
    let (out, err, code) = run(&format!(
        "set -o noclobber; g(){{ echo in; }}; g >| {q1}; echo after >| {q2}"
    ));
    let first = std::fs::read_to_string(&q1).unwrap();
    let second = std::fs::read_to_string(&q2).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert_eq!(first, "in\n", "the call's clobber target");
    assert_eq!(second, "after\n", "the next command's clobber target");
}

/// A clobber write and a `N>&-` close on the same call: the write applies for
/// the call, fd 3 is closed inside it, and the restore reopens fd 3 on its
/// original file afterwards.
#[test]
fn clobber_call_restores_the_closed_fd_target() {
    let (in_path, _sinpath) = temp_path("clobber_closed_in");
    let (q, _sq) = temp_path("clobber_closed_q");
    write_file(&in_path, "hello\n");
    std::fs::write(&q, b"old\n").unwrap();
    let (out, err, code) = run(&format!(
        "set -o noclobber; exec 3< {in_path}; g(){{ echo x; }}; g >| {q} 3>&-; cat <&3; echo after"
    ));
    let body = std::fs::read_to_string(&q).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hello\nafter\n", "stdout={out:?}");
    assert_eq!(body, "x\n");
}

// ── task #180: a redirection written on a function DEFINITION ──────────────
//
// POSIX #2.4 / bash: the tail of `f() { …; } > a` belongs to the definition, so
// the definition stores it and every call applies it — the definition itself runs
// as if it had none. Every expectation below is bash 5.3.20's answer, measured
// against `result/bin/fdshell`; the rows bash and fdshell disagree on say so.

/// The definition's write applies at the call, and the shell's stdout is back for
/// the next command (the call scope restores; the definition's scope sits inside
/// it, so a definition and a call redirect compose in that order).
#[test]
fn definition_redirect_applies_at_the_call() {
    let (a, _sa) = temp_path("def_write_a");
    let (out, err, code) = run(&format!("f(){{ echo f; }} > {a}; f; echo after"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "after\n", "stdout={out:?}");
    assert_eq!(body(&a), "f\n");
}

/// A definition that only redirects runs no command: nothing is written at
/// definition time and the file is never created (bash: no file, and the `ls`
/// after it fails at rc 2).
#[test]
fn a_redirect_only_definition_creates_no_file() {
    let (a, _sa) = temp_path("def_only_a");
    let (out, err, code) = run(&format!("f(){{ :; }} > {a}; ls {a}"));
    assert_eq!(out, "", "stdout={out:?}");
    assert_eq!(
        code, 2,
        "bash rc 2 (the `ls` of a missing file): stderr={err:?}"
    );
    assert!(!std::path::Path::new(&a).exists(), "bash creates no file");
}

/// A target that cannot be opened fails the **call**, not the definition: bash
/// defines at rc 0 and fails the call at rc 1 with its body unrun. fdshell's own
/// message rides stderr; the codes are what the row pins.
#[test]
fn a_failing_target_fails_the_call_not_the_definition() {
    let (out, err, code) =
        run("f(){ echo f; } > /nope/x; echo def=$?; f; echo call=$?; echo last=$?");
    assert_eq!(out, "def=0\ncall=1\nlast=0\n", "stderr={err:?}");
    assert_eq!(code, 0);
    assert!(
        !err.is_empty(),
        "both shells report the failed open on stderr, each in its own words"
    );
}

/// A call-time redirect composes with the definition's: bash lets the
/// **definition** win (its scope opens inside the call, so it applies last), and
/// both files are still created — the loser was opened too.
#[test]
fn the_definition_wins_over_a_call_time_redirect() {
    let (a, _sa) = temp_path("def_win_a");
    let (b, _sb) = temp_path("def_win_b");
    let (out, err, code) = run(&format!("f(){{ echo f; }} > {a}; f > {b}"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(body(&a), "f\n", "bash: the definition's target wins");
    assert_eq!(body(&b), "", "the call's own target is opened, empty");
}

/// An append on the definition is re-applied at every call: two calls, two lines
/// (bash's `f\nf`).
#[test]
fn definition_append_is_reapplied_at_every_call() {
    let (a, _sa) = temp_path("def_append_a");
    let (out, err, code) = run(&format!("f(){{ echo f; }} >> {a}; f; f"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(body(&a), "f\nf\n");
}

/// `2>` on the definition sends the call's stderr to the file while stdout is
/// untouched, and `2>&1` on the definition follows stdout (bash measures both
/// rows, fdshell answers identically).
#[test]
fn definition_stderr_and_dup_redirects_match_bash() {
    let (e, _se) = temp_path("def_stderr_e");
    let (out, err, code) = run(&format!(
        "f(){{ echo f; echo e >&2; }} 2> {e}; f; echo after"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "f\nafter\n", "the body's stdout is untouched");
    assert_eq!(body(&e), "e\n", "the body's stderr lands in the file");
    let (out, err, code) = run("f(){ echo f; } 2>&1; f; echo after");
    assert_eq!((out.as_str(), code), ("f\nafter\n", 0), "stderr={err:?}");
}

/// A here-doc and a here-string written on the definition feed the body at every
/// call (bash: the body line, then the here-string word).
#[test]
fn definition_heredoc_and_herestring_tails_feed_the_body() {
    let (out, err, code) = run("f(){ cat; } <<E\nbody\nE\nf; echo after");
    assert_eq!((out.as_str(), code), ("body\nafter\n", 0), "stderr={err:?}");
    let (out, err, code) = run("f(){ cat; } <<<hs; f; echo after");
    assert_eq!((out.as_str(), code), ("hs\nafter\n", 0), "stderr={err:?}");
}

/// The `&>` family on the definition: one open shared by fd 1 and fd 2, so the
/// body's two streams land in the file in the order they were written (bash's
/// `o\ne`).
#[test]
fn definition_combined_redirect_shares_one_open() {
    let (a, _sa) = temp_path("def_combined_a");
    let (out, err, code) = run(&format!("f(){{ echo o; echo e >&2; }} &> {a}; f; echo out"));
    assert_eq!((out.as_str(), code), ("out\n", 0), "stderr={err:?}");
    assert_eq!(body(&a), "o\ne\n");
}

/// A definition target is expanded **at call time** (bash measures the file named
/// by the variable's value then, and the file named by the **call's** argument),
/// which is why the store keeps the parsed list, never a pre-expanded path.
#[test]
fn definition_target_words_expand_at_call_time() {
    let (a, _sa) = temp_path("def_expand_a");
    let (b, _sb) = temp_path("def_expand_b");
    let (out, err, code) = run(&format!(
        "v={a}; f(){{ echo f; }} > \"$v\"; v={b}; f; f; echo done; test -e {a}; echo rc=$?"
    ));
    assert_eq!((out.as_str(), code), ("done\nrc=1\n", 0), "stderr={err:?}");
    assert_eq!(
        body(&b),
        "f\n",
        "both calls wrote it — the stored list is not consumed, and `>` truncates per call"
    );
    let (x, _sx) = temp_path("def_expand_x");
    let (out, err, code) = run(&format!("f(){{ echo f; }} > \"${{1}}\"; f {x}; echo done"));
    assert_eq!((out.as_str(), code), ("done\n", 0), "stderr={err:?}");
    assert_eq!(body(&x), "f\n", "the file named by the call's argument");
}

/// Last-wins **inside** the definition's own list, per target fd (bash leaves `a`
/// empty and `b` holds the output; both files exist).
#[test]
fn definition_list_is_last_wins_per_fd() {
    let (a, _sa) = temp_path("def_last_a");
    let (b, _sb) = temp_path("def_last_b");
    let (out, err, code) = run(&format!("f(){{ echo f; }} > {a} > {b}; f"));
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert_eq!(body(&a), "");
    assert_eq!(body(&b), "f\n");
}

/// A backgrounded definition with a tail: bash loses the definition with the fork
/// (no file, and the call reports `command not found`). Task **#705** moved
/// fdshell to that parity: the definition is a job, so the parent's store never
/// learns the function and the call reports it. bash's rc is 127, fdshell's own
/// "command not found" is rc 1 — the rc wording is fdshell's, the **state fact**
/// (no file, no function) is the parity. Measured 2026-12-09 against bash
/// 5.3.20.
#[test]
fn backgrounded_definition_loses_its_tail_in_the_child() {
    let (a, _sa) = temp_path("def_bg_a");
    let (out, err, code) = run(&format!("f(){{ echo f; }} > {a} & sleep 0.3; f"));
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "bash: nothing runs, rc 127; stderr={err:?}"
    );
    assert!(
        !std::path::Path::new(&a).exists(),
        "bash creates no file at all: {:?}",
        std::fs::read_to_string(&a)
    );
}

/// A definition with a tail as a pipeline stage: bash forks the stage, so the
/// definition dies there and the file never appears. fdshell's span claim stops at
/// the pipeline `|`, so the tail is the definition's and the stage tail is the
/// parse layer's `unexpected pipe` — both agree that no file is created.
#[test]
fn definition_tail_in_a_pipeline_stage_creates_no_file() {
    let (a, _sa) = temp_path("def_pipe_a");
    let (out, err, code) = run(&format!("f(){{ echo f; }} > {a} | cat"));
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "bash: rc 127 (no function), no file; stderr={err:?}"
    );
    assert!(
        err.contains("pipe"),
        "bash's own answer is no file; stderr={err:?}"
    );
    assert!(!std::path::Path::new(&a).exists(), "bash: no file");
}

/// The control that keeps the claim **redirect-only**: a plain word behind the
/// closing brace is the documented define-and-call idiom (bash rejects the line at
/// rc 2; fdshell defines and runs the word), so the byte rule must decline it and
/// leave the definition ending at its brace.
#[test]
fn a_plain_word_behind_the_brace_is_not_part_of_the_definition() {
    let (out, err, code) = run("f(){ echo hi; } echo tail");
    assert_eq!(
        (out.as_str(), code),
        ("tail\n", 0),
        "bash rc 2: stderr={err:?}"
    );
    assert_eq!(out, "tail\n");
    let (out, err, code) = run("f(){ echo hi; } f");
    assert_eq!(
        (out.as_str(), code),
        ("hi\n", 0),
        "bash rc 2: stderr={err:?}"
    );
}

/// A quoted operator word behind the brace is word data (task #247's rule for the
/// definer words), so the byte rule declines it: the definition ends at its brace
/// and the quoted word is the idiom's data — the row the byte rule and the
/// collectors must agree on.
#[test]
fn a_quoted_operator_word_behind_the_brace_stays_word_data() {
    let (out, err, code) = run("f(){ echo hi; } \">\" /dev/null; f");
    assert_eq!(
        (out.as_str(), code),
        ("hi\n", 0),
        "bash rc 2: stderr={err:?}"
    );
}

// ---------------------------------------------------------------------------
// Task #181: the assignment / `unset` / `umask` statement forms are simple
// commands, so POSIX #2.4 gives their redirections to the scope. Rows measured
// against bash 5.3.20 (default mode) and the new binary.
// ---------------------------------------------------------------------------

/// `x=1 > a` is the assignment form's own redirect: the file is created and
/// truncated, the assignment survives the statement, and the shell's stdout is
/// back for the next word.
#[test]
fn an_assignment_statement_applies_its_redirect() {
    let (a, _sa) = temp_path("assign_stmt");
    let (out, err, code) = run(&format!("x=1 > {a}; echo \"x=[$x]\"; echo rc=$?"));
    assert_eq!((out.as_str(), code), ("x=[1]\nrc=0\n", 0), "stderr={err:?}");
    assert_eq!(body(&a), "", "the file is created and truncated");
}

/// A redirect in the middle belongs to the whole command: every assignment word
/// applies, and the operator word is not a command word.
#[test]
fn an_assignment_word_behind_a_redirect_applies_too() {
    let (a, _sa) = temp_path("assign_behind");
    let (out, err, code) = run(&format!(
        "x=1 > {a} y=2; echo \"x=[$x] y=[$y]\"; echo rc=$?"
    ));
    assert_eq!(
        (out.as_str(), code),
        ("x=[1] y=[2]\nrc=0\n", 0),
        "stderr={err:?}"
    );
    assert_eq!(body(&a), "");
}

/// `unset x > a`: the file is created for the statement's duration and the
/// builtin's own name is what `$_` reports afterwards; the unset itself took
/// effect.
#[test]
fn an_unset_statement_applies_its_redirect() {
    let (a, _sa) = temp_path("unset_stmt");
    let (out, err, code) = run(&format!(
        "x=keep; unset x > {a}; echo \"[$_]\"; echo \"x=[$x]\"; echo rc=$?"
    ));
    assert_eq!(
        (out.as_str(), code),
        ("[x]\nx=[]\nrc=0\n", 0),
        "stderr={err:?}"
    );
    assert_eq!(body(&a), "");
}

/// `unset > a` — no operands at all: bash answers `$_` = `unset`, rc 0, file
/// created. The detector still has to run the redirect it found.
#[test]
fn a_bare_unset_statement_applies_its_redirect() {
    let (a, _sa) = temp_path("unset_bare");
    let (out, err, code) = run(&format!("unset > {a}; echo \"[$_]\"; echo rc=$?"));
    assert_eq!(
        (out.as_str(), code),
        ("[unset]\nrc=0\n", 0),
        "stderr={err:?}"
    );
    assert_eq!(body(&a), "");
}

/// `umask 022 > a`: the operand stays the operand, the mask is set, and the file
/// is the redirect's. The following report prints to the shell's stdout again.
#[test]
fn an_umask_statement_applies_its_redirect() {
    let (a, _sa) = temp_path("umask_stmt");
    let (out, err, code) = run(&format!(
        "umask 022 > {a}; echo \"mask=[$(umask)]\"; echo rc=$?"
    ));
    assert_eq!(
        (out.as_str(), code),
        ("mask=[0022]\nrc=0\n", 0),
        "stderr={err:?}"
    );
    assert_eq!(body(&a), "");
}

/// The three `umask` report forms write their report into the file, and the shell's
/// stdout is back for the next statement — the report is the builtin's own output,
/// so the redirect is the only way to see it.
#[test]
fn the_umask_report_forms_write_to_the_file() {
    for (script, want) in [
        ("umask 022; umask > {a}; echo rc=$?", "0022\n"),
        ("umask 022; umask -p > {a}; echo rc=$?", "umask 0022\n"),
        ("umask 022; umask -S > {a}; echo rc=$?", "u=rwx,g=rx,o=rx\n"),
    ] {
        let (a, _sa) = temp_path("umask_report");
        let (out, err, code) = run(&script.replace("{a}", &a));
        assert_eq!(
            (out.as_str(), code),
            ("rc=0\n", 0),
            "{script}: stderr={err:?}"
        );
        assert_eq!(body(&a), want, "{script}");
    }
}

/// `umask 2> a`: the fd prefix moves only that stream — the report still comes to
/// the shell's stdout, the file stays empty, rc 0.
#[test]
fn an_fd_prefixed_redirect_on_umask_lands() {
    let (a, _sa) = temp_path("umask_fd");
    let (out, err, code) = run(&format!("umask 022; umask 2> {a}; echo rc=$?"));
    assert_eq!((out.as_str(), code), ("0022\nrc=0\n", 0), "stderr={err:?}");
    assert_eq!(body(&a), "");
}

/// The scope closes when the statement ends: the next statement's redirect writes
/// to its own file, and the assignment from the first statement is gone again —
/// exactly the neighbour's behavior the parser now shares.
#[test]
fn the_scope_closes_before_the_next_statement() {
    let (a, _sa) = temp_path("scope_a");
    let (b, _sb) = temp_path("scope_b");
    let (out, err, code) = run(&format!("x=1 > {a}; echo hi > {b}; echo rc=$?"));
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err:?}");
    assert_eq!(body(&a), "");
    assert_eq!(body(&b), "hi\n");
}

/// A redirect that cannot be opened on a *regular* word reports and continues with
/// status 1 — bash's default-mode answer, which fdshell already gave (the file is
/// never created, so nothing to read back).
#[test]
fn a_failing_open_on_an_assignment_reports_and_continues() {
    let (_s, scratch) = temp_path("failing_assign");
    let (out, err, code) = run(&format!(
        "cd {} 2>/dev/null; x=1 > nodir-x/y; echo rc=$?; echo after",
        scratch.display()
    ));
    assert_eq!(
        (out.as_str(), code),
        ("rc=1\nafter\n", 0),
        "bash 5.3.20 continues the script; stderr={err:?}"
    );
    assert!(err.contains("redirection failed"), "stderr={err:?}");
}

/// A failing open on `unset` or `umask` — the SPECIAL list — is decided by the
/// posix bit (task #631). bash's default mode continues for both rows (report,
/// status 1, `after` at rc 0), and so does fdshell now. Under `set -o posix`
/// fdshell ends the run at rc 1 for both: `unset` agrees with bash's posix mode,
/// and `umask` is fdshell's **divergence** — bash's posix mode continues for
/// `umask` because it is not a POSIX special builtin, while fdshell's SPECIAL list
/// carries it as the documented UNIX extension (README accepted divergence).
#[test]
fn a_special_statement_open_converts_or_aborts_on_the_posix_bit() {
    for script in [
        "cd {scratch} 2>/dev/null; x=1; unset x > nodir-x/y; echo rc=$?; echo after",
        "cd {scratch} 2>/dev/null; umask 022 > nodir-x/y; echo rc=$?; echo after",
    ] {
        let (_s, scratch) = temp_path("failing_special");
        let dir = scratch.display().to_string();
        let (out, err, code) = run(&script.replace("{scratch}", &dir));
        assert_eq!(
            (out.as_str(), code),
            ("rc=1\nafter\n", 0),
            "{script}: stderr={err:?}"
        );
        assert!(
            err.contains("redirection failed"),
            "{script}: stderr={err:?}"
        );

        let (_s, scratch) = temp_path("failing_special_posix");
        let dir = scratch.display().to_string();
        let (out, err, code) = run(&format!(
            "set -o posix; {}",
            script.replace("{scratch}", &dir)
        ));
        assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
        assert!(err.contains("redirection failed"), "stderr={err:?}");
    }
}

// ---------------------------------------------------------------------------
// Task #708: `break`, `continue` and `return` are simple commands too, so
// POSIX #2.4 gives their redirections to the statement's scope. Rows measured
// against bash 5.3.20 (default mode) and the new binary.
// ---------------------------------------------------------------------------

/// `break 1 > a` and `break "1" > a` (quote removal leaves the count as data):
/// the file is the redirect's, the loop exits, and the shell's stdout is back.
#[test]
fn a_break_statement_applies_its_redirect() {
    for script in [
        "for i in 1; do break 1 > {a}; done; echo after",
        "for i in 1; do break \"1\" > {a}; done; echo after",
    ] {
        let (a, _sa) = temp_path("break_stmt");
        let script = script.replace("{a}", &a);
        let (out, err, code) = run(&script);
        assert_eq!(
            (out.as_str(), code),
            ("after\n", 0),
            "{script}: stderr={err:?}"
        );
        assert_eq!(body(&a), "", "{script}");
    }
}

/// `continue > a` inside a loop: the redirect belongs to the statement, so the
/// loop's own output still reaches the shell's stdout.
#[test]
fn a_continue_statement_does_not_swallow_the_loop_output() {
    let (a, _sa) = temp_path("continue_stmt");
    let (out, err, code) = run(&format!(
        "for i in 1 2; do echo body; continue > {a}; done; echo rc=$?"
    ));
    assert_eq!(
        (out.as_str(), code),
        ("body\nbody\nrc=0\n", 0),
        "stderr={err:?}"
    );
    assert_eq!(body(&a), "");
}

/// `return 3 > a` keeps its status (the function's own exit status is state, not
/// an fd), and the bare `return > a` form works the same way.
#[test]
fn a_return_statement_applies_its_redirect() {
    let (a, _sa) = temp_path("return_status");
    let (out, err, code) = run(&format!("f(){{ return 3 > {a}; }}; f; echo $?"));
    assert_eq!((out.as_str(), code), ("3\n", 0), "stderr={err:?}");
    assert_eq!(body(&a), "");

    let (a, _sa) = temp_path("return_bare");
    let (out, err, code) = run(&format!("f(){{ return > {a}; }}; f; echo after"));
    assert_eq!((out.as_str(), code), ("after\n", 0), "stderr={err:?}");
    assert_eq!(body(&a), "");
}

/// The scope closes at the statement's end (the description's row): the next
/// statement's redirect writes to its own file.
#[test]
fn the_control_statement_scope_restores_before_the_next_statement() {
    let (a, _sa) = temp_path("ctl_a");
    let (b, _sb) = temp_path("ctl_b");
    let (out, err, code) = run(&format!(
        "for i in 1; do break > {a}; done; echo hi > {b}; cat {b}"
    ));
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err:?}");
    assert_eq!(body(&a), "");
    assert_eq!(body(&b), "hi\n");
}

/// Every redirect arm the owners answer is taken at a control statement: the
/// `&>` family creates one file for both streams, `2>&1` and `<<<` create none,
/// and `> a 2> b` creates both (the source-order rule).
#[test]
fn the_fd_prefixed_and_combined_arms_apply_to_a_break() {
    for (script, a_created, b_created) in [
        ("for i in 1; do break &> {a}; done; echo after", true, false),
        ("for i in 1; do break 2>&1; done; echo after", false, false),
        ("for i in 1; do break <<< x; done; echo after", false, false),
        (
            "for i in 1; do break 1 > {a} 2> {b}; done; echo after",
            true,
            true,
        ),
    ] {
        let (a, _sa) = temp_path("ctl_arm_a");
        let (b, _sb) = temp_path("ctl_arm_b");
        let script = script.replace("{a}", &a).replace("{b}", &b);
        let (out, err, code) = run(&script);
        assert_eq!(
            (out.as_str(), code),
            ("after\n", 0),
            "{script}: stderr={err:?}"
        );
        assert_eq!(std::path::Path::new(&a).exists(), a_created, "{script}");
        assert_eq!(std::path::Path::new(&b).exists(), b_created, "{script}");
    }
}

/// A failing open on a control statement converts in the default mode: the
/// report ends the command and the run continues (bash's measured answer) —
/// task #771 widened the gate to the whole runtime family, and these arms ride
/// `failing::pass` with their own names. Under `set -o posix` the special
/// builtin keeps the abort: the run ends at rc 1, nothing after runs —
/// `bash --posix`'s measured answer for both rows.
#[test]
fn a_failing_open_on_a_control_statement_follows_the_mode() {
    for script in [
        "cd {dir} 2>/dev/null; for i in 1; do break > nodir-x/y; done; echo after",
        "cd {dir} 2>/dev/null; for i in 1; do continue > nodir-x/y; done; echo after",
    ] {
        let (_s, scratch) = temp_path("failing_ctl");
        let (out, err, code) = run(&script.replace("{dir}", &scratch.display().to_string()));
        assert_eq!(
            (out.as_str(), code),
            ("after\n", 0),
            "{script}: stderr={err:?}"
        );
        assert!(
            err.contains("redirection failed"),
            "{script}: stderr={err:?}"
        );
    }
    let (_s, scratch) = temp_path("failing_ctl_posix");
    let script = format!(
        "cd {} 2>/dev/null; set -o posix; for i in 1; do break > nodir-x/y; done; echo after",
        scratch.display()
    );
    let (out, err, code) = run(&script);
    assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
    assert!(
        err.contains("redirection failed"),
        "{script}: stderr={err:?}"
    );
}

/// The same failing open inside a function converts in the default mode: the
/// statement's own gate lands it before any report can escape the body (task
/// #771). Under `set -o posix` the special builtin keeps the abort, and the
/// report escapes the body to end the run — `run/parent.rs` propagates a
/// body's own report for the frames the gate does not reach (bash --posix
/// measured: rc 1, no tail). The `unset`, `umask` and assignment arms convert
/// in the default mode as they always did (rc 0, `after` runs).
#[test]
fn a_failing_open_on_a_control_statement_in_a_function_follows_the_mode() {
    for script in [
        "f(){ return > nodir-x/y; }; f; echo after",
        "f(){ break > nodir-x/y; }; f; echo after",
    ] {
        let (_s, scratch) = temp_path("failing_ctl_fn");
        let (out, err, code) = run(&script.replace("{dir}", &scratch.display().to_string()));
        assert_eq!(
            (out.as_str(), code),
            ("after\n", 0),
            "{script}: stderr={err:?}"
        );
        assert!(
            err.contains("redirection failed"),
            "{script}: stderr={err:?}"
        );
    }
    let (_s, scratch) = temp_path("failing_ctl_fn_posix");
    let script = format!(
        "cd {} 2>/dev/null; set -o posix; f(){{ return > nodir-x/y; }}; f; echo after",
        scratch.display()
    );
    let (out, err, code) = run(&script);
    assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
    assert!(
        err.contains("redirection failed"),
        "{script}: stderr={err:?}"
    );
}

/// The rows that stay divergent, pinned **as measured** so they cannot drift:
/// the operand-count grammar and the `<<` arm are untouched by task #708, so a
/// quoted operator word and the pidvar spelling stay word data and the count
/// grammar rejects them. None of these creates a file.
#[test]
fn the_control_statements_keep_their_divergent_rows() {
    for (script, message) in [
        (
            "for i in 1; do break 1 2; done",
            "takes at most one argument",
        ),
        ("f(){ return 1 2; }; f", "return takes at most one argument"),
        (
            "for i in 1; do break > {a} b; done",
            "count must be a positive integer",
        ),
        (
            "for i in 1; do break \">a\"; done",
            "count must be a positive integer",
        ),
        (
            "for i in 1; do break abc > {a}; done",
            "count must be a positive integer",
        ),
        (
            "for i in 1; do break <<EOF; done",
            "count must be a positive integer",
        ),
        ("f(){ return <<EOF; }; f", "status must be an integer"),
        (
            "for i in 1; do break &>&job; done",
            "count must be a positive integer",
        ),
    ] {
        let (a, _sa) = temp_path("ctl_divergent");
        let script = script.replace("{a}", &a);
        let (out, err, code) = run(&script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains(message), "{script}: stderr={err:?}");
        assert!(
            !std::path::Path::new(&a).exists(),
            "{script}: a parse error creates no file"
        );
    }
}

/// A fatal expansion while opening the redirect scope of a parent-side
/// handler ends the run (task #798): the scope-open arm lands it fatal,
/// so the tail never runs — for a user function and for an in-process
/// builtin alike. A non-fatal open failure still converts and the tail
/// runs.
#[test]
fn a_fatal_expansion_in_a_handler_redirect_scope_ends_the_run() {
    for script in [
        "set -u; f(){ echo in-f; }; f > $undef; echo after",
        "set -u; : > $undef; echo after",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert_eq!(
            err.matches("unbound variable").count(),
            1,
            "{script}: stderr={err:?}"
        );
        assert!(
            !err.contains("already reported once"),
            "{script}: stderr={err:?}"
        );
    }
    for script in [
        "f(){ :; }; f > /nonexistent-xyz/f; echo after",
        ": > /nonexistent-xyz/f; echo after",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("after\n", 0),
            "{script}: stderr={err:?}"
        );
        assert!(
            err.contains("redirection failed"),
            "{script}: stderr={err:?}"
        );
        assert!(
            !err.contains("already reported once"),
            "{script}: stderr={err:?}"
        );
    }
}
