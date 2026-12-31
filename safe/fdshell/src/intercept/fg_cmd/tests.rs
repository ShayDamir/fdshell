#![allow(clippy::unwrap_used)]

use super::render::{command_line, report_line};
use super::*;
use sys::ShortCStr;

/// A row of the snapshot the resolver reads: the slot data, the stored command, the launch
/// stamp and the state the listing computed at list time.
fn row(name: Option<&str>, pid: i32, cmd: &str, launch_seq: u64, state: JobState) -> JobRow {
    JobRow {
        name: name.map(word),
        pid: sys::Pid::from_raw(pid),
        cmd: word(cmd),
        launch_seq,
        state,
    }
}

/// An operand word exactly as the caller hands it over.
fn word(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

/// Everything still alive can be brought forward — a stopped job and a backgrounded one
/// alike (bash runs both, and a job that is already running simply ignores the resume). A
/// termination cannot: bash still lists it on the same line it died on and answers
/// `job has terminated` at rc 1 (measured), which the gate raises as `JobTerminated`.
#[test]
fn every_live_job_can_be_brought_forward() {
    assert!(can_bring_forward(&JobState::Stopped));
    assert!(can_bring_forward(&JobState::Running));
    assert!(!can_bring_forward(&JobState::Terminated));
}

/// The line `fg` prints for the job it brings forward is the command exactly as the creation
/// site stored it, verbatim, as one line — the same text bash prints (on its own channel).
#[test]
fn the_printed_line_is_the_stored_command_verbatim() {
    let stopped = row(None, 4242, "cat", 0, JobState::Stopped);
    assert_eq!(command_line(&stopped).unwrap(), b"cat\n".to_vec());
    let named = row(Some("job"), 4242, "true &>&job", 1, JobState::Running);
    assert_eq!(command_line(&named).unwrap(), b"true &>&job\n".to_vec());
}

/// A stop is reported with the word the wait answered, not the word the snapshot computed
/// before it: the state is computed at list time and never stored, so the row this run
/// resolved still says what it said when the run began.
#[test]
fn a_stop_is_reported_with_the_stopped_word() {
    let stale = row(None, 4242, "cat", 0, JobState::Running);
    assert_eq!(
        report_line(&stale, "+").unwrap(),
        b"[4242] + Stopped cat\n".to_vec()
    );
    let named = row(Some("job"), 4343, "sleep 30", 1, JobState::Stopped);
    assert_eq!(
        report_line(&named, "-").unwrap(),
        b"[job] - Stopped sleep 30\n".to_vec()
    );
}
