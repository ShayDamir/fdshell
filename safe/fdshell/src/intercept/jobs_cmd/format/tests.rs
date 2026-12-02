#![allow(clippy::unwrap_used)]

use super::*;
use alloc::vec;
use alloc::vec::Vec;
use sys::ShortCStr;

/// The argument words as the parser sees them, straight off a parsed command line.
fn args(words: &[&str]) -> Vec<ShortCStr> {
    words
        .iter()
        .map(|word| ShortCStr::from_vec(word.as_bytes().to_vec()).unwrap())
        .collect()
}

/// A job row with everything the rendering reads except the marker.
fn row_at(name: Option<&str>, pid: i32, cmd: &str, launch_seq: u64, state: JobState) -> JobRow {
    JobRow {
        name: name.map(|n| ShortCStr::from_vec(n.as_bytes().to_vec()).unwrap()),
        pid: sys::Pid::from_raw(pid),
        cmd: ShortCStr::from_vec(cmd.as_bytes().to_vec()).unwrap(),
        launch_seq,
        state,
    }
}

/// The measured matrix (bash 5.3.9, `bash -c`): the **last** flag seen picks the
/// shape, across words or inside a cluster, and no flags at all is the plain
/// report line. Consumption follows the shape — the row below for each cell is in
/// `safe/fdshell/tests/jobs.rs`.
#[test]
fn the_last_flag_seen_picks_the_shape() {
    let cases: Vec<(&[&str], Format)> = vec![
        (&[], Format::Report { pgid_column: false }),
        (&["-l"], Format::Report { pgid_column: true }),
        (&["-p"], Format::PidList),
        (&["-pl"], Format::Report { pgid_column: true }),
        (&["-lp"], Format::PidList),
        (&["-p", "-l"], Format::Report { pgid_column: true }),
        (&["-l", "-p"], Format::PidList),
    ];
    for (words, want) in cases {
        let (got, specs) = parse(&args(words), "jobs").unwrap();
        assert_eq!(got, want, "`jobs {}`", words.join(" "));
        assert!(
            specs.is_empty(),
            "`jobs {}` has no operand",
            words.join(" ")
        );
    }
}

/// Task #678's sort: a flag stays a flag and every job-ID word becomes an operand,
/// either way round and in any number. The shape still comes from the flags alone —
/// the matrix above is unchanged by a ride-along operand — and what an operand
/// picks is the resolver's rule (`state/jobs/spec.rs`), so this pin is only the
/// sorting.
#[test]
fn flags_and_job_ids_are_sorted_into_their_own_lists() {
    let cases: Vec<(&[&str], Format, usize)> = vec![
        (&["-l", "%1"], Format::Report { pgid_column: true }, 1),
        (&["%1", "-p"], Format::PidList, 1),
        (&["%2", "%1"], Format::Report { pgid_column: false }, 2),
        (&["-p", "%sleep", "%?x"], Format::PidList, 2),
        (&["%1"], Format::Report { pgid_column: false }, 1),
    ];
    for (words, want_format, want_operands) in cases {
        let (got_format, specs) = parse(&args(words), "jobs").unwrap();
        assert_eq!(got_format, want_format, "`jobs {}`", words.join(" "));
        assert_eq!(specs.len(), want_operands, "`jobs {}`", words.join(" "));
    }
}

/// The words `jobs` rejects: bash's no-ops (`-x`, `--`, the bare `-`) never reach
/// the printing here. bash itself rejects `foo` and a cluster mixing a third letter
/// in, but answers the rest — `-x` silently at rc 0, `--` and the bare `-` (with its
/// leading-`%` warning) by listing everything, and `%1` by listing that job
/// (measured, task #678); fdshell rejects them all, and README task #677 records
/// the divergence family. The arg the user typed is the §4.2 data the variant
/// carries.
#[test]
fn every_word_that_is_not_one_of_the_two_flags_is_rejected() {
    for arg in ["foo", "-x", "--", "-", "-px"] {
        let report = parse(&args(&[arg]), "jobs").unwrap_err();
        assert!(
            matches!(
                report.current_context(),
                CmdError::InvalidArgument { arg: "jobs" }
            ),
            "the arg `{arg}` must be rejected"
        );
    }
}

/// A named row keeps its name in the job slot; the rendering is the template
/// exactly, single spaces, one character of marker.
#[test]
fn a_named_row_is_the_posix_shape() {
    let row = row_at(
        Some("job"),
        4242,
        "builtin true &>&job",
        0,
        JobState::Terminated,
    );
    assert_eq!(
        render(&row, "+", false).unwrap(),
        b"[job] + Terminated builtin true &>&job\n".to_vec()
    );
}

/// A nameless row answers with its pid in the job slot — the documented mapping —
/// and the plain-space marker shows as the template's own spacing.
#[test]
fn a_nameless_row_uses_the_pid_slot() {
    let row = row_at(None, 4242, "sleep 0.3", 0, JobState::Running);
    assert_eq!(
        render(&row, " ", false).unwrap(),
        b"[4242]   Running sleep 0.3\n".to_vec()
    );
}

/// `-l` inserts the process-group-id column between the marker and the state word;
/// the slot keeps the task name, so the named shape is fdshell's own (bash has no
/// named jobs).
#[test]
fn the_pid_column_prints_the_pid_and_keeps_the_name_in_the_slot() {
    let row = row_at(
        Some("job"),
        4242,
        "builtin true &>&job",
        0,
        JobState::Terminated,
    );
    assert_eq!(
        render(&row, "+", true).unwrap(),
        b"[job] + 4242 Terminated builtin true &>&job\n".to_vec()
    );
}

/// A nameless row prints its pid twice on `-l`: the slot is the pid already (the
/// documented mapping), and the column is the pid again, because the job's group is
/// named by its first process and for a nameless job that process is the job.
#[test]
fn a_nameless_row_prints_its_pid_twice_with_the_column() {
    let row = row_at(None, 4242, "sleep 0.3", 0, JobState::Running);
    assert_eq!(
        render(&row, "+", true).unwrap(),
        b"[4242] + 4242 Running sleep 0.3\n".to_vec()
    );
}

/// The `-p` shape is the pid alone, one per line, and it is the same bytes for a
/// named and a nameless row alike — the pid is known for both, and it is the only
/// portable thing `jobs` can print (POSIX says so of `-p`).
#[test]
fn the_pid_line_names_nothing_but_the_pid() {
    let named = row_at(
        Some("job"),
        4242,
        "builtin true &>&job",
        0,
        JobState::Terminated,
    );
    let nameless = row_at(None, 4242, "sleep 0.3", 1, JobState::Running);
    assert_eq!(pid_line(&named), b"4242\n".to_vec());
    assert_eq!(pid_line(&nameless), b"4242\n".to_vec());
    assert_eq!(pid_line(&named), pid_line(&nameless));
}

/// The `Stopped` word in both report shapes: the plain line, and the line with the
/// process-group column, where the column prints the pid — in job-control mode the group
/// id, because every job owns a group named by its first process (task #18).
#[test]
fn a_stopped_row_prints_the_stopped_word() {
    let row = row_at(Some("job"), 4242, "sleep 20", 0, JobState::Stopped);
    assert_eq!(
        render(&row, "+", false).unwrap(),
        b"[job] + Stopped sleep 20\n".to_vec()
    );
    assert_eq!(
        render(&row, "+", true).unwrap(),
        b"[job] + 4242 Stopped sleep 20\n".to_vec()
    );
}

/// The three pieces every report line is built from — the slot-and-marker head, the state
/// word, the command column — are shared with `fg`/`bg` (task #18), which assemble them into
/// their own lines: `bg`'s resumed line is the listing's shape with ` &` on the command, and
/// `fg`'s stop report is the same with the word the wait answered. Pinned once, here.
#[test]
fn the_pieces_every_line_is_built_from() {
    let named = row_at(Some("job"), 4242, "true &>&job", 0, JobState::Stopped);
    let nameless = row_at(None, 4343, "sleep 30", 1, JobState::Stopped);
    assert_eq!(head(&named, "+").unwrap(), b"[job] + ".to_vec());
    assert_eq!(head(&nameless, "-").unwrap(), b"[4343] - ".to_vec());
    assert_eq!(cmd_bytes(&named).unwrap(), b"true &>&job");
    assert_eq!(word(&JobState::Stopped), b"Stopped");
    assert_eq!(word(&JobState::Running), b"Running");
    assert_eq!(word(&JobState::Terminated), b"Terminated");
}
