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
