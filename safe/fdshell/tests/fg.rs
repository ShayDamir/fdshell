#![allow(clippy::unwrap_used)]

//! `fg` off job control (task #18): like `bg`, the command belongs to the shell that has
//! job control, and a non-interactive run has none — bash answers `no job control` at rc 1
//! for every operand shape (measured, plan §2) and fdshell answers its own line at the same
//! rc, the run aborting there through the error channel.
//!
//! The interactive half — the command line printed for a job brought forward, the run with
//! the terminal, the no-jobs answer — is pinned in `tests/job_control.rs`, where the pty
//! gives the shell job control.

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> std::process::Output {
    Command::new(BIN).args(["-c", script]).output().unwrap()
}

fn rc(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

fn stderr(out: &std::process::Output) -> String {
    str::from_utf8(&out.stderr).unwrap().to_string()
}

fn stdout(out: &std::process::Output) -> String {
    str::from_utf8(&out.stdout).unwrap().to_string()
}

/// No operand, no job control: bash's answer, and fdshell's at bash's rc.
#[test]
fn fg_off_job_control_is_reported_at_rc_1() {
    let out = run("fg");
    assert_eq!(rc(&out), 1, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("fg: no job control"),
        "stderr={}",
        stderr(&out)
    );
}

/// An operand does not change the answer, whatever form it is: the gate answers before the
/// job table is read. bash measures the same for a job ID, for the default job's form, and
/// for a bare pid (its own rule insists on the `%`, and it says so in a warning line first).
#[test]
fn fg_with_an_operand_off_job_control_is_the_same_answer() {
    for script in [
        "sleep 2 & fg %1",
        "sleep 2 & fg %+",
        "sleep 2 & fg 12345",
        "sleep 2 & fg %sleep",
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 1, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stderr(&out).contains("fg: no job control"),
            "`{script}`: stderr={}",
            stderr(&out)
        );
    }
}

/// The no-operand and unknown-operand shapes with the monitor bit on (task #684): the
/// gate opens and the resolver answers — `current` for the no-operand row, the word named
/// for `%99`, and a bare pid as fdshell's own handle. bash measures the same rc 1 for
/// every row (its lines are the same words unquoted, and for the bare pid it insists on
/// the `%` with a warning first — the divergence README records); fdshell answers its own
/// line and the run ends there through the error channel.
#[test]
fn fg_with_monitor_on_answers_through_the_resolver_at_rc_1() {
    for (script, needle) in [
        ("set -m; fg", "fg: 'current': no such job"),
        ("set -m; fg %99", "fg: '%99': no such job"),
        ("set -m; fg 12345", "fg: '12345': no such job"),
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 1, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stderr(&out).contains(needle),
            "`{script}`: stderr={}",
            stderr(&out)
        );
    }
}

/// An operand that names a live job is answered for real: `fg` announces the job with its
/// **command line** and runs it to completion, rc 0 — measured against bash in this same
/// shape (the announcement and the rc are what both shells agree on; the jobs are
/// half-second ones because the row waits for the one it names).
#[test]
fn fg_with_monitor_on_runs_the_job_it_names() {
    for script in [
        "set -m; sleep 0.5 & fg %1; echo rc=$?",
        "set -m; sleep 0.5 & fg %+; echo rc=$?",
        "set -m; sleep 0.5 & fg %sleep; echo rc=$?",
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 0, "`{script}`: stderr={}", stderr(&out));
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("sleep 0.5"),
            "`{script}`: the announcement is the job's command line: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

/// XCU's removal, `fg`'s half (task #681): `fg` removes the job it waited for from the
/// list known in the shell when it terminates. Measured against bash 5.3.20 on this host
/// (2026-12-03): the announcement line, then `rc=0`, and `jobs` prints **nothing** — the
/// run ends at rc 0. fdshell before the change printed `[pid] + Terminated sleep 0.5` and
/// **failed** — the listing's report-then-forget reap answered `ECHILD` for the child
/// `fg`'s own wait had already taken (`jobs_cmd.rs` → `task/reap.rs`) — aborting the run
/// at rc 1; with the removal in `fg` the answer is the measured shape (the announcement
/// rides fdshell's report channel, stdout, and nothing is re-announced — the status is
/// `$?` only, the prompt boundary's rule for a death the shell has already waited for).
#[test]
fn fg_forgets_the_job_it_waited_for() {
    let out = run("set -m; sleep 0.5 & fg; jobs; echo rc=$?");
    assert_eq!(
        rc(&out),
        0,
        "the run completes at 0, as bash measures: stderr={}",
        stderr(&out)
    );
    let stdout = stdout(&out);
    assert!(
        stdout.contains("sleep 0.5"),
        "the announcement of the job `fg` ran lands first: {stdout}"
    );
    assert!(
        !stdout.contains("Terminated"),
        "the job is gone from the list `jobs` knows: {stdout}"
    );
    assert!(stdout.contains("rc=0"), "the run was not aborted: {stdout}");
}

/// The resolver twin of the same pin: the operand shape changes nothing — `fg %sleep`
/// picks the same job through the shared resolver (#678) and the same XCU removal closes
/// the run. Measured against bash in the same shape: announcement, then `rc=0`, `jobs`
/// silent, run rc 0 (2026-12-03).
#[test]
fn fg_forgets_the_job_the_operand_names() {
    let out = run("set -m; sleep 0.5 & fg %sleep; jobs; echo rc=$?");
    assert_eq!(
        rc(&out),
        0,
        "the run completes at 0, as bash measures: stderr={}",
        stderr(&out)
    );
    let stdout = stdout(&out);
    assert!(
        stdout.contains("sleep 0.5"),
        "the announcement of the named job lands first: {stdout}"
    );
    assert!(
        !stdout.contains("Terminated"),
        "the job is gone from the list `jobs` knows: {stdout}"
    );
    assert!(stdout.contains("rc=0"), "the run was not aborted: {stdout}");
}
