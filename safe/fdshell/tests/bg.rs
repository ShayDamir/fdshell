#![allow(clippy::unwrap_used)]

//! `bg` off job control (task #18): the command belongs to the shell that has job
//! control, and a non-interactive run has none. bash answers `no job control` at rc 1 for
//! every operand shape (measured, plan §2) and fdshell answers the same line at the same
//! rc — one line, its own wording, the run aborting there through the error channel.
//!
//! The interactive half of the command — the report line for a resumed job, the rc-0
//! report for a job already in the background, the no-jobs answer — is pinned in
//! `tests/job_control.rs`, where the pty gives the shell job control.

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

/// No operand, no job control: bash's answer, and fdshell's at bash's rc.
#[test]
fn bg_off_job_control_is_reported_at_rc_1() {
    let out = run("bg");
    assert_eq!(rc(&out), 1, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("bg: no job control"),
        "stderr={}",
        stderr(&out)
    );
}

/// An operand does not change the answer: `bg` is refused before the job table is read
/// (measured against bash, which says the same for `bg %1`).
#[test]
fn bg_with_an_operand_off_job_control_is_the_same_answer() {
    for script in ["sleep 2 & bg", "sleep 2 & bg %1", "sleep 2 & bg %+"] {
        let out = run(script);
        assert_eq!(rc(&out), 1, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stderr(&out).contains("bg: no job control"),
            "`{script}`: stderr={}",
            stderr(&out)
        );
    }
}

/// The no-operand and unknown-operand shapes with the monitor bit on (task #684): the
/// gate opens and the resolver answers — `current` for the no-operand row, the word named
/// for `%99`, a bare pid as fdshell's own handle. bash measures rc 1 for every row (its
/// lines are the same words unquoted, and for the bare pid it insists on the `%` with a
/// warning first — the divergence README records); fdshell answers its own line and the
/// run ends there through the error channel.
#[test]
fn bg_with_monitor_on_answers_through_the_resolver_at_rc_1() {
    for (script, needle) in [
        ("set -m; bg", "bg: 'current': no such job"),
        ("set -m; bg %99", "bg: '%99': no such job"),
        ("set -m; bg 12345", "bg: '12345': no such job"),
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

/// A job already in the background gets fdshell's rc-0 report, naming the word as typed
/// (`current` with no operand, the resolver's rule; bash names the job number it has —
/// measured against bash in this shape, and the rc is what both shells agree on, the
/// reason the answer is not the rc-1 error family).
#[test]
fn bg_with_monitor_on_reports_an_already_backgrounded_job_at_rc_0() {
    for (script, needle) in [
        (
            "set -m; sleep 1 & bg; true",
            "bg: job current already in background",
        ),
        (
            "set -m; sleep 1 & bg %1; true",
            "bg: job %1 already in background",
        ),
        (
            "set -m; sleep 1 & bg %+; true",
            "bg: job %+ already in background",
        ),
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 0, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stderr(&out).contains(needle),
            "`{script}`: stderr={}",
            stderr(&out)
        );
    }
}
