#![allow(clippy::unwrap_used)]

use super::*;
use alloc::string::{String, ToString};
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
fn row_at(name: Option<&str>, pid: i32, cmd: &str, launch_seq: u64, terminated: bool) -> JobRow {
    JobRow {
        name: name.map(|n| ShortCStr::from_vec(n.as_bytes().to_vec()).unwrap()),
        pid: sys::Pid::from_raw(pid),
        cmd: ShortCStr::from_vec(cmd.as_bytes().to_vec()).unwrap(),
        launch_seq,
        terminated,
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
        assert_eq!(
            parse(&args(words), "jobs").unwrap(),
            want,
            "`jobs {}`",
            words.join(" ")
        );
    }
}

/// The words `jobs` rejects: job specs are a non-goal of the epic, and bash's
/// no-ops (`-x`, `--`, the bare `-`) never reach the printing here. bash itself
/// rejects `foo` and a cluster mixing a third letter in, but does accept `%1`,
/// `-x`, `--` and `-`; fdshell rejects them all, and README task #677 records the
/// divergence family. The arg the user typed is the §4.2 data the variant carries.
#[test]
fn every_word_that_is_not_one_of_the_two_flags_is_rejected() {
    for arg in ["foo", "%1", "-x", "--", "-", "-px"] {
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

/// `+` is the most recent launch, `-` the one before it, whatever table each came
/// from; everything older gets the plain space. Computed over the whole snapshot
/// before any removal, so a three-row listing marks only its last two rows
/// (bash measures the same).
#[test]
fn the_last_two_launches_carry_the_markers() {
    let rows: Vec<JobRow> = vec![
        row_at(None, 1, "echo a", 0, false),
        row_at(Some("n1"), 2, "echo b &>&n1", 1, false),
        row_at(Some("n2"), 3, "echo c &>&n2", 2, false),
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

/// A named row keeps its name in the job slot; the rendering is the template
/// exactly, single spaces, one character of marker.
#[test]
fn a_named_row_is_the_posix_shape() {
    let row = row_at(Some("job"), 4242, "builtin true &>&job", 0, true);
    assert_eq!(
        render(&row, "+", false).unwrap(),
        b"[job] + Terminated builtin true &>&job\n".to_vec()
    );
}

/// A nameless row answers with its pid in the job slot — the documented mapping —
/// and the plain-space marker shows as the template's own spacing.
#[test]
fn a_nameless_row_uses_the_pid_slot() {
    let row = row_at(None, 4242, "sleep 0.3", 0, false);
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
    let row = row_at(Some("job"), 4242, "builtin true &>&job", 0, true);
    assert_eq!(
        render(&row, "+", true).unwrap(),
        b"[job] + 4242 Terminated builtin true &>&job\n".to_vec()
    );
}

/// A nameless row prints its pid twice on `-l`: the slot is the pid already (the
/// documented mapping), and the column is the pid again, because fdshell has no
/// process groups to show there.
#[test]
fn a_nameless_row_prints_its_pid_twice_with_the_column() {
    let row = row_at(None, 4242, "sleep 0.3", 0, false);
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
    let named = row_at(Some("job"), 4242, "builtin true &>&job", 0, true);
    let nameless = row_at(None, 4242, "sleep 0.3", 1, false);
    assert_eq!(pid_line(&named), b"4242\n".to_vec());
    assert_eq!(pid_line(&nameless), b"4242\n".to_vec());
    assert_eq!(pid_line(&named), pid_line(&nameless));
}
