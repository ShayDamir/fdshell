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
