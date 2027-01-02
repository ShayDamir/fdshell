#![allow(clippy::unwrap_used)]

//! `set --max-jobs` (task #950): the live background-job cap. The job tables
//! hold one `pidfd` per job, so an uncapped `sleep &` loop spends fds and
//! processes without bound; the cap refuses a launch pre-fork once the live
//! table is full, and `wait` frees slots. The cap is queryable (bare form)
//! and changeable, `0` forbids every background launch, and replacing a
//! pidvar job under its own name is not table growth.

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

/// The `jobs` listing's rows: one per line, each starting with `[`.
fn job_lines(out: &std::process::Output) -> usize {
    stdout(out)
        .lines()
        .filter(|line| line.starts_with('['))
        .count()
}

/// The bare form reports the default cap and answers rc 0.
#[test]
fn bare_max_jobs_prints_the_default() {
    let out = run("set --max-jobs");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "128\n");
}

/// At the cap the third plain `&` launch is refused before it forks: the
/// shell reports the limit, keeps exactly two jobs, and `wait` still returns
/// cleanly — no orphaned child was spawned for the refused launch.
#[test]
fn max_jobs_cap_refuses_the_third_plain_launch() {
    let out = run("set --max-jobs 2\nsleep 2 &\nsleep 2 &\nsleep 2 &\njobs\nwait");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("job limit reached (2)"),
        "stderr={}",
        stderr(&out)
    );
    assert_eq!(job_lines(&out), 2, "stdout={}", stdout(&out));
}

/// `wait` reaps the table, so a slot frees and the next launch succeeds.
#[test]
fn wait_frees_a_job_slot() {
    let out = run("set --max-jobs 1\nsleep 0.2 &\nwait;\nsleep 0.2 &\njobs\nwait");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert!(
        !stderr(&out).contains("job limit"),
        "stderr={}",
        stderr(&out)
    );
    assert_eq!(job_lines(&out), 1, "stdout={}", stdout(&out));
}

/// `0` forbids every background launch: the launch errors, no job is
/// recorded, and the shell carries on at rc 1 for that statement.
#[test]
fn max_jobs_zero_blocks_the_first_launch() {
    let out = run("set --max-jobs 0\nsleep 1 &\necho launched=$?\njobs\necho jobs_rc=$?");
    assert!(
        stderr(&out).contains("job limit reached (0)"),
        "stderr={}",
        stderr(&out)
    );
    assert_eq!(job_lines(&out), 0, "stdout={}", stdout(&out));
    assert!(
        stdout(&out).contains("launched=1"),
        "stdout={}",
        stdout(&out)
    );
    assert!(
        stdout(&out).contains("jobs_rc=0"),
        "stdout={}",
        stdout(&out)
    );
}

/// The pidvar form joins the same table, so it is capped too: the second
/// distinct name is refused and exactly one job is listed.
#[test]
fn max_jobs_pidvar_launch_is_capped() {
    let out = run("set --max-jobs 1; sleep 2 &>&a; sleep 2 &>&b; jobs; wait");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("job limit reached (1)"),
        "stderr={}",
        stderr(&out)
    );
    assert_eq!(job_lines(&out), 1, "stdout={}", stdout(&out));
}

/// Replacing the job already under the same name evicts it — no table growth
/// — so it stays allowed at the cap.
#[test]
fn max_jobs_pidvar_replacement_of_the_same_name_is_exempt() {
    let out = run("set --max-jobs 1; sleep 2 &>&a; sleep 2 &>&a; jobs; wait");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert!(
        !stderr(&out).contains("job limit"),
        "stderr={}",
        stderr(&out)
    );
    assert_eq!(job_lines(&out), 1, "stdout={}", stdout(&out));
}

/// A bad value reports and leaves the previous limit in force.
#[test]
fn bad_max_jobs_value_keeps_the_previous_limit() {
    let out = run("set --max-jobs 3; set --max-jobs x; set --max-jobs");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("set --max-jobs: 'x' is not a job count"),
        "stderr={}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "3\n");
}
