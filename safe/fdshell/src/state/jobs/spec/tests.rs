#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::state::jobs::list::JobState;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// A word exactly as the caller hands it over: bytes, no assumptions.
fn word(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

/// One row of a snapshot: the stored command text and the launch stamp the
/// resolver reads, plus the name the both-tables row needs and the state the
/// listing would have computed — no child is forked, so it is the plain
/// `Running`; the resolver is pure logic over the snapshot `list.rs` produces.
fn row(name: Option<&str>, cmd: &str, launch_seq: u64) -> JobRow {
    JobRow {
        name: name.map(word),
        pid: sys::Pid::from_raw(4242),
        cmd: word(cmd),
        launch_seq,
        state: JobState::Running,
    }
}

/// Parse then select, the two entry points the builtins call.
fn resolve(rows: &[JobRow], spec: &str) -> Result<usize, Report<CmdError>> {
    Jobs::new().select(rows, &parse(&word(spec)).unwrap(), "jobs")
}

/// The index the word selects; `None` is the resolver's error answer.
fn picked(rows: &[JobRow], spec: &str) -> Option<usize> {
    resolve(rows, spec).ok()
}

/// `+` is the most recent launch, `-` the one before it, whatever table each came
/// from; everything older gets the plain space. Computed over the whole snapshot
/// before any removal, so a three-row listing marks only its last two rows
/// (bash measures the same).
#[test]
fn the_last_two_launches_carry_the_markers() {
    let rows: Vec<JobRow> = vec![
        row(None, "echo a", 0),
        row(Some("n1"), "echo b &>&n1", 1),
        row(Some("n2"), "echo c &>&n2", 2),
    ];
    let markers: Vec<String> = (0..rows.len())
        .map(|index| marker_at(rows.len(), index).to_string())
        .collect();
    assert_eq!(markers, vec![" ", "-", "+"]);
    // One job carries `+`; two are `-` then `+`.
    assert_eq!(marker_at(1, 0), "+");
    assert_eq!(marker_at(2, 0), "-");
    assert_eq!(marker_at(2, 1), "+");
}

/// A word that is not a job ID is the caller's rejection rule, so the resolver
/// answers nothing at all for it (the `jobs` builtin has always rejected these).
#[test]
fn parse_returns_none_for_a_word_that_is_not_a_job_id() {
    for text in ["foo", "-x", "--", "-", "1", "sleep", ""] {
        assert!(parse(&word(text)).is_none(), "`{text}` is not a job ID");
    }
}

/// `%%` and `%+` are the current job — the one this shell most recently put in the
/// background or stopped — and the bare `%` is the same job, not "every match":
/// bash measures `jobs %` as `[2]+ …` at rc 0 with two jobs, which is why the
/// prefix arm is never asked about an empty string.
#[test]
fn the_two_percent_forms_answer_the_current_job() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "sleep 40", 1)];
    for spec in ["%", "%%", "%+"] {
        assert_eq!(picked(&rows, spec), Some(1), "`jobs {spec}`");
    }
}

/// `%-` is the job before the current one, counted over the whole snapshot.
#[test]
fn the_minus_form_answers_the_previous_launch() {
    let rows = vec![
        row(None, "echo a", 0),
        row(None, "echo b", 1),
        row(None, "echo c", 2),
    ];
    assert_eq!(picked(&rows, "%-"), Some(1));
    assert_eq!(picked(&rows, "%+"), Some(2));
}

/// One job is **both** current and previous: bash's `jobs %-` on a single job
/// prints its `[1]+` row at rc 0 (measured), so this is not [`marker_at`] read
/// backwards.
#[test]
fn a_single_job_is_both_current_and_previous() {
    let rows = vec![row(None, "sleep 30", 0)];
    assert_eq!(picked(&rows, "%+"), Some(0));
    assert_eq!(picked(&rows, "%-"), Some(0));
}

/// `%n` is the launch order from 1 — both sides of the `+ 1` measured, so neither
/// a `[0]` slot nor a `[1]` slot is a silent off-by-one.
#[test]
fn the_number_is_the_launch_order_from_one() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "sleep 40", 1)];
    assert_eq!(picked(&rows, "%1"), Some(0));
    assert_eq!(picked(&rows, "%2"), Some(1));
}

/// A number nothing was launched as is the no-match error, at both ends: `%0`, and
/// a digit run past `u64`, which bash answers the same way without panicking
/// (measured, rc 1 both).
#[test]
fn an_unreachable_number_is_the_no_match_error() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "sleep 40", 1)];
    for spec in ["%0", "%99999999999999999999999"] {
        let report = resolve(&rows, spec).unwrap_err();
        assert!(
            matches!(
                report.current_context(),
                CmdError::NoSuchJob("jobs", typed) if typed.eq_bytes(spec.as_bytes())
            ),
            "`jobs {spec}`: {report:?}"
        );
    }
}

/// A number whose job a report has already forgotten stays gone — the numbers are
/// the launch stamps, and a removal takes only its own number with it (bash
/// measures `[1] [3]` and `no such job` for `%2`).
#[test]
fn a_forgotten_job_number_stays_gone() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "sleep 50", 2)];
    assert_eq!(picked(&rows, "%1"), Some(0));
    assert_eq!(picked(&rows, "%3"), Some(1));
    let report = resolve(&rows, "%2").unwrap_err();
    assert!(
        matches!(
            report.current_context(),
            CmdError::NoSuchJob("jobs", typed) if typed.eq_bytes(b"%2")
        ),
        "{report:?}"
    );
}

/// `%str` is the unique job whose command **begins** with `str`, read on the stored
/// text (bash's printed ` &` is decoration, so `%sleep 30 &` matches nothing).
#[test]
fn a_unique_prefix_selects_that_job() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "true", 1)];
    assert_eq!(picked(&rows, "%sleep"), Some(0));
    assert_eq!(picked(&rows, "%sleep 30"), Some(0));
}

/// Two matches are the user's error — bash says `ambiguous job spec` and its
/// no-such-job line, at rc 1; fdshell says one actionable line (README #678).
#[test]
fn two_prefix_matches_are_ambiguous() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "sleep 40", 1)];
    let report = resolve(&rows, "%sleep").unwrap_err();
    assert!(
        matches!(
            report.current_context(),
            CmdError::AmbiguousJobSpec("jobs", typed) if typed.eq_bytes(b"%sleep")
        ),
        "{report:?}"
    );
}

/// `%?str` is the unique job whose command **contains** `str`.
#[test]
fn a_unique_contains_selects_that_job() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "sleep 45", 1)];
    assert_eq!(picked(&rows, "%?45"), Some(1));
    assert_eq!(picked(&rows, "%?ep 3"), Some(0));
}

/// Two contains-matches are the same error, and the empty needle is in every
/// command — `%?` alone matches every row, so at two rows it is ambiguous and at
/// one it is that row (both measured against bash).
#[test]
fn two_contains_matches_are_ambiguous() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "sleep 40", 1)];
    for spec in ["%?leep", "%?"] {
        let report = resolve(&rows, spec).unwrap_err();
        assert!(
            matches!(
                report.current_context(),
                CmdError::AmbiguousJobSpec("jobs", typed) if typed.eq_bytes(spec.as_bytes())
            ),
            "`jobs {spec}`: {report:?}"
        );
    }
}

/// The lone job answers the empty needle — the other half of the rule that makes
/// `%?` an arm of its own, and the reason it is not a dead arm.
#[test]
fn the_lone_job_answers_the_empty_needle() {
    let rows = vec![row(None, "sleep 30", 0)];
    assert_eq!(picked(&rows, "%?"), Some(0));
}

/// A digit run with a tail is a prefix, not a number: bash reads `%1abc` as a
/// string spec and answers no such job (measured).
#[test]
fn a_number_with_a_tail_is_a_prefix_that_matches_nothing() {
    let rows = vec![row(None, "sleep 30", 0), row(None, "echo 1abc", 1)];
    let report = resolve(&rows, "%1abc").unwrap_err();
    assert!(
        matches!(
            report.current_context(),
            CmdError::NoSuchJob("jobs", typed) if typed.eq_bytes(b"%1abc")
        ),
        "{report:?}"
    );
}

/// Both tables are one launch order: the named job is picked by its number and by
/// a prefix of its stored text (the redirect tail is part of that text, the epic
/// #149 rule), exactly as the listing renders it.
#[test]
fn both_tables_are_one_launch_order() {
    let rows = vec![
        row(None, "echo a", 0),
        row(Some("job"), "echo b &>&job", 1),
        row(None, "echo c", 2),
    ];
    assert_eq!(picked(&rows, "%2"), Some(1));
    assert_eq!(picked(&rows, "%echo b"), Some(1));
    assert_eq!(picked(&rows, "%?&>&job"), Some(1));
}

/// An empty table answers the no-match error for every form — including the three
/// that name a job by position and the two that read a string (bash measures rc 1
/// for all of them).
#[test]
fn nothing_on_an_empty_table() {
    let rows: Vec<JobRow> = Vec::new();
    for spec in ["%", "%%", "%+", "%-", "%1", "%sleep", "%?"] {
        let report = resolve(&rows, spec).unwrap_err();
        assert!(
            matches!(
                report.current_context(),
                CmdError::NoSuchJob("jobs", typed) if typed.eq_bytes(spec.as_bytes())
            ),
            "`jobs {spec}`: {report:?}"
        );
    }
}

/// A row with the pid `jobs` would print in its slot: the bare-pid handle reads it, so
/// the rows of this test must be tellable apart by it.
fn row_with_pid(name: Option<&str>, pid: i32, cmd: &str, launch_seq: u64) -> JobRow {
    JobRow {
        name: name.map(word),
        pid: sys::Pid::from_raw(pid),
        cmd: word(cmd),
        launch_seq,
        state: JobState::Running,
    }
}

/// Resolve an already-parsed word — the entry point `jobs`, `fg` and `bg` share, so the
/// command name is the only thing that differs between their errors.
fn select(rows: &[JobRow], spec: &Spec, command: &'static str) -> Result<usize, Report<CmdError>> {
    Jobs::new().select(rows, spec, command)
}

/// The grammar `fg`/`bg` use is `parse` plus fdshell's own two handles — `&name` (the
/// named table's identity, the `waitpid` precedent) and a bare pid (the slot of a nameless
/// job, the `wait $!` precedent), both of which bash insists on writing with a `%`
/// (measured: it warns and answers `no such job`). A word that is none of the forms is the
/// caller's rejection rule, and bash's answer for it is a warning line then `no such job`
/// at rc 1 — one line for fdshell, at the same rc.
#[test]
fn the_operand_grammar_adds_fdshells_own_two_handles() {
    for text in ["%1", "%%", "%+", "%-", "%sleep", "%?sleep"] {
        let parsed = parse_operand(&word(text));
        assert!(parsed.is_some(), "`{text}` is a job ID");
        assert!(parsed.unwrap().word().eq_bytes(text.as_bytes()));
    }
    assert!(parse_operand(&word("&job")).is_some());
    assert!(parse_operand(&word("4242")).is_some());
    assert!(parse_operand(&word("&")).is_none());
    assert!(parse_operand(&word("job")).is_none());
    assert!(parse_operand(&word("")).is_none());
}

/// No operand is the default job — the current one, the most recent launch — and the word
/// its no-match error prints is `current` (measured against bash: `fg: current: no such
/// job`, `bg: current: no such job`, rc 1 for both).
#[test]
fn no_operand_is_the_default_job_and_calls_itself_current() {
    let rows = vec![
        row_with_pid(None, 4242, "sleep 30", 0),
        row_with_pid(Some("job"), 4343, "sleep 40", 1),
    ];
    assert_eq!(select(&rows, &default_job(), "fg").unwrap(), 1);
    assert!(default_job().word().eq_bytes(b"current"));
    let report = select(&[], &default_job(), "bg").unwrap_err();
    assert!(
        matches!(
            report.current_context(),
            CmdError::NoSuchJob("bg", typed) if typed.eq_bytes(b"current")
        ),
        "{report:?}"
    );
}

/// The two handles answer the jobs they name: the named table's job by its task name, the
/// nameless one by its pid. A name the table does not hold and a pid that is no job's slot
/// are the same two user errors the job-ID forms give, at the same rc.
#[test]
fn the_two_handles_answer_the_jobs_they_name() {
    let rows = vec![
        row_with_pid(Some("job"), 4242, "true &>&job", 0),
        row_with_pid(None, 4343, "sleep 30", 1),
    ];
    assert_eq!(
        select(&rows, &parse_operand(&word("&job")).unwrap(), "bg").unwrap(),
        0
    );
    assert_eq!(
        select(&rows, &parse_operand(&word("4343")).unwrap(), "fg").unwrap(),
        1
    );
    for text in ["&other", "9999"] {
        let spec = parse_operand(&word(text)).unwrap();
        let report = select(&rows, &spec, "bg").unwrap_err();
        assert!(
            matches!(
                report.current_context(),
                CmdError::NoSuchJob("bg", typed) if typed.eq_bytes(text.as_bytes())
            ),
            "`bg {text}`: {report:?}"
        );
    }
}
