#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The `jobs` builtin core (task #675): one line per job of **both** tables, the
//! state computed at list time, the termination a run reports then forgotten, and
//! the `+`/`-` markers over the whole snapshot in ascending launch order.
//!
//! Every shape this file pins was measured against bash 5.3.9 in the same mode
//! (`bash -c`): empty table silent at rc 0, a reported termination gone from the
//! next listing, a single job carrying `+`, the previous launch `-`, older rows a
//! plain space, ascending launch order. Where the models part — fdshell's one
//! computed state word `Running`/`Terminated` where bash says `Done`/`Exit n`,
//! and the command column rendered verbatim where bash appends ` &` to a running
//! row — the row pins fdshell's words and README task #677 records it.
//!
//! Anon rows are parsed, never compared byte for byte: their job slot is the
//! child pid, and pids are not deterministic in a test. Named rows keep their
//! task name in that slot, so those lines are exact.

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> std::process::Output {
    Command::new(BIN).args(["-c", script]).output().unwrap()
}

fn rc(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

fn stdout(out: &std::process::Output) -> String {
    str::from_utf8(&out.stdout).unwrap().to_string()
}

fn stderr(out: &std::process::Output) -> String {
    str::from_utf8(&out.stderr).unwrap().to_string()
}

/// The four fields of one printed line: the job slot (a task name or a pid), the
/// marker (`+`, `-`, or the plain space the template gives an older row), the
/// state word and the command column.
#[derive(Debug)]
struct Row {
    slot: String,
    marker: char,
    state: String,
    cmd: String,
}

fn parse(line: &str) -> Row {
    let bytes = line.as_bytes();
    let close = bytes.iter().position(|b| *b == b']').unwrap();
    let marker = bytes[close + 2] as char;
    let tail = &line[close + 4..];
    let (state, cmd) = tail.split_once(' ').unwrap();
    Row {
        slot: line[..close].trim_start_matches('[').to_string(),
        marker,
        state: state.to_string(),
        cmd: cmd.to_string(),
    }
}

/// The printed lines, in the order they came (the listing is deterministic).
fn rows(out: &std::process::Output) -> Vec<String> {
    stdout(out).lines().map(str::to_string).collect()
}

/// An empty table prints nothing and succeeds (bash does the same).
#[test]
fn an_empty_table_prints_nothing() {
    let out = run("jobs");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
}

/// The canonical POSIX shape: a plain-`&` job that has finished is reported once
/// and then removed from the list, so the next listing is silent (measured
/// against bash, which prints `[1]+  Done …` then nothing).
#[test]
fn a_reported_termination_is_the_last_thing_said_about_a_job() {
    let out = run("sleep 0.3 &\nsleep 0.7\njobs\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 1, "the second listing is silent: {lines:?}");
    let row = parse(&lines[0]);
    assert_eq!(row.marker, '+', "a single job carries the newest marker");
    assert_eq!(row.state, "Terminated");
    assert_eq!(row.cmd, "sleep 0.3");
    assert!(
        !row.slot.is_empty() && row.slot.chars().all(|c| c.is_ascii_digit()),
        "the anon slot is the pid: {row:?}"
    );
}

/// A running job is listed, listed again, and kept: reporting is only the
/// listing's business for a termination. The two lines are byte-identical (same
/// pid, same state), and the row ends with `wait;` — the reaping is the last
/// thing the script does (LESSONS, the background-job pin rule).
#[test]
fn a_running_job_is_listed_twice_and_kept() {
    let out = run("sleep 2 &\nsleep 0.4\njobs\njobs\nwait;\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 2, "both listings show the job: {lines:?}");
    assert_eq!(lines[0], lines[1], "the same job, the same line");
    let row = parse(&lines[0]);
    assert_eq!(row.marker, '+');
    assert_eq!(row.state, "Running");
    assert_eq!(
        row.cmd, "sleep 2",
        "the stored text, verbatim (bash appends ` &`)"
    );
}

/// Both tables in one listing, in ascending launch order: the plain-`&` job
/// first, then the two `&>&name` ones, and the markers fall on the last two
/// launches only. All three have finished, so one listing reports all of them and
/// the next is silent — POSIX removes every reported job's pid from the list, and
/// the order is the one `Jobs` stamped.
#[test]
fn markers_and_forgetting_cover_both_tables() {
    let out = run("sleep 0.3 &\ntrue &>&n1\ntrue &>&n2\nsleep 0.9\njobs\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 3, "one line per job, then silence: {lines:?}");
    let oldest = parse(&lines[0]);
    assert_eq!(oldest.marker, ' ', "an older row gets the plain space");
    assert_eq!(oldest.state, "Terminated");
    assert_eq!(oldest.cmd, "sleep 0.3");
    assert!(oldest.slot.chars().all(|c| c.is_ascii_digit()));
    assert_eq!(lines[1], "[n1] - Terminated true &>&n1");
    assert_eq!(lines[2], "[n2] + Terminated true &>&n2");
}

/// The two states in one listing: the terminated rows vanish from the second
/// listing, the running row survives alone — and alone it carries `+` (bash
/// measures exactly this, its own job numbers aside). `wait;` reaps the survivor
/// as the script's last act.
#[test]
fn a_terminated_row_vanishes_and_the_running_row_stays() {
    let out = run("sleep 2 &\ntrue &\nsleep 0.9\njobs\njobs\nwait;\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 3, "two rows, then the one survivor: {lines:?}");
    let running = parse(&lines[0]);
    assert_eq!(running.marker, '-', "the previous launch");
    assert_eq!(running.state, "Running");
    assert_eq!(running.cmd, "sleep 2");
    let done = parse(&lines[1]);
    assert_eq!(done.marker, '+', "the most recent launch");
    assert_eq!(done.state, "Terminated");
    assert_eq!(done.cmd, "true");
    let survivor = parse(&lines[2]);
    assert_eq!(survivor.slot, running.slot, "the same job, still running");
    assert_eq!(survivor.marker, '+');
    assert_eq!(survivor.state, "Running");
}

/// A failed write to the user's standard output is a domain error the user can
/// act on (STYLE §4.7, the `hash` precedent in `tests/hash.rs`), so `jobs` says
/// it and the run aborts at rc 1. bash is silent at rc 0 here — the divergence
/// README task #677 records; the text and the rc are pinned, never a source frame.
#[test]
fn a_failing_write_is_reported() {
    let out = run("sleep 0.3 &\nsleep 0.8\njobs >/dev/full\n");
    assert_eq!(
        rc(&out),
        1,
        "the write failure is reported, stdout={}",
        stdout(&out)
    );
    assert!(
        stderr(&out).contains("jobs: failed to write to standard output"),
        "the variant's own text: {}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "", "nothing reaches stdout");
}
