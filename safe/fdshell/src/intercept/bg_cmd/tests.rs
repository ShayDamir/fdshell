#![allow(clippy::unwrap_used)]

use super::render::{already_line, report_line};
use super::*;
use crate::state::jobs::spec::{default_job, parse_operand};
use sys::ShortCStr;

/// A row of the snapshot the resolver reads: the slot data (a task name, or the pid of a
/// nameless job), the stored command, the launch stamp and the state the listing computed.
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

/// A stopped job is resumed; an already-backgrounded one is reported, and the report is a
/// report — bash's measured rc for it is 0, not the rc-1 error family.
#[test]
fn a_stopped_job_is_resumed_and_a_running_one_is_reported() {
    assert_eq!(action(&JobState::Stopped), Some(Action::Resume));
    assert_eq!(action(&JobState::Running), Some(Action::Already));
}

/// A termination answers no action at all: `bg` cannot put a finished job in the
/// background, and bash still lists it on the same line it died on (measured:
/// `job has terminated` at rc 1), which the gate raises as `JobTerminated`.
#[test]
fn a_terminated_job_answers_no_action() {
    assert_eq!(action(&JobState::Terminated), None);
}

/// The report line of a resumed job — bash's `[slot] marker command &`, in fdshell's
/// single-spaced, verbatim-command style, with the slot rule of the listing (the task name
/// of a named job, the pid of a nameless one) and the marker the whole snapshot gives.
#[test]
fn the_report_line_is_the_resumed_shape() {
    let nameless = row(None, 4242, "sleep 30", 1, JobState::Stopped);
    assert_eq!(
        report_line(&nameless, "+").unwrap(),
        b"[4242] + sleep 30 &\n".to_vec()
    );
    let named = row(Some("job"), 4242, "true &>&job", 0, JobState::Stopped);
    assert_eq!(
        report_line(&named, "-").unwrap(),
        b"[job] - true &>&job &\n".to_vec()
    );
}

/// The already-backgrounded report names the job by the word as typed — the operand's own
/// text, which is `&name`, a pid, or `current` when nothing was typed (bash names a job
/// number here; fdshell has none, the listing's rule).
#[test]
fn the_already_backgrounded_report_names_the_word_as_typed() {
    assert_eq!(
        already_line(&parse_operand(&word("&job")).unwrap()).unwrap(),
        b"bg: job &job already in background\n".to_vec()
    );
    assert_eq!(
        already_line(&parse_operand(&word("4242")).unwrap()).unwrap(),
        b"bg: job 4242 already in background\n".to_vec()
    );
    assert_eq!(
        already_line(&default_job()).unwrap(),
        b"bg: job current already in background\n".to_vec()
    );
}

/// The operand grammar `bg` uses is the resolver's: every job-ID form `jobs` takes, plus
/// fdshell's own two handles, and a word that is none of them is the caller's rejection
/// rule — bash's answer for such a word is a warning line then `no such job` at rc 1.
#[test]
fn the_operand_grammar_is_the_resolvers_plus_fdshells_own_handles() {
    for text in ["%1", "%%", "%+", "%-", "%sleep", "%?sleep"] {
        let parsed = parse_operand(&word(text));
        assert!(parsed.is_some(), "`{text}` is a job ID");
        assert!(parsed.unwrap().word().eq_bytes(text.as_bytes()));
    }
    assert!(parse_operand(&word("&job")).is_some());
    assert!(parse_operand(&word("4242")).is_some());
    assert!(parse_operand(&word("job")).is_none());
    assert!(parse_operand(&word("&")).is_none());
}
