#![allow(clippy::unwrap_used)]

use super::lines::push_pid;
use super::*;
use sys::ShortCStr;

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
        row.render("+", false).unwrap(),
        b"[job] + Terminated builtin true &>&job\n".to_vec()
    );
}

/// A nameless row answers with its pid in the job slot — the documented mapping —
/// and the plain-space marker shows as the template's own spacing.
#[test]
fn a_nameless_row_uses_the_pid_slot() {
    let row = row_at(None, 4242, "sleep 0.3", 0, JobState::Running);
    assert_eq!(
        row.render(" ", false).unwrap(),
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
        row.render("+", true).unwrap(),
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
        row.render("+", true).unwrap(),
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

/// A negative pid keeps its sign (the `format!("{}", pid)` shape): only a
/// real pid is ever printed, but the sign rule is pinned so it cannot drift.
#[test]
fn push_pid_keeps_a_negative_sign() {
    let mut out = Vec::new();
    push_pid(&mut out, sys::Pid::from_raw(-1));
    assert_eq!(out, b"-1".to_vec());
    let mut out = Vec::new();
    push_pid(&mut out, sys::Pid::from_raw(0));
    assert_eq!(out, b"0".to_vec());
}

/// The `Stopped` word in both report shapes: the plain line, and the line with the
/// process-group column, where the column prints the pid — in job-control mode the group
/// id, because every job owns a group named by its first process (task #18).
#[test]
fn a_stopped_row_prints_the_stopped_word() {
    let row = row_at(Some("job"), 4242, "sleep 20", 0, JobState::Stopped);
    assert_eq!(
        row.render("+", false).unwrap(),
        b"[job] + Stopped sleep 20\n".to_vec()
    );
    assert_eq!(
        row.render("+", true).unwrap(),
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
    assert_eq!(named.head("+").unwrap(), b"[job] + ".to_vec());
    assert_eq!(nameless.head("-").unwrap(), b"[4343] - ".to_vec());
    assert_eq!(named.cmd_bytes().unwrap(), b"true &>&job");
    assert_eq!(JobState::Stopped.word(), b"Stopped");
    assert_eq!(JobState::Running.word(), b"Running");
    assert_eq!(JobState::Terminated.word(), b"Terminated");
}

/// The launch line's shape (task #695): `[<job-number>] <pid>\n`, where the bracketed token
/// is the **job number** the launch stamp answers (`launch_seq + 1`, the number `%n` reads)
/// and never the listing's slot — the two shapes are different lines of one family.
#[test]
fn the_launch_line_names_the_job_number_and_the_pid() {
    assert_eq!(
        launch_line(0, sys::Pid::from_raw(4242)),
        b"[1] 4242\n".to_vec()
    );
    assert_eq!(
        launch_line(4, sys::Pid::from_raw(7)),
        b"[5] 7\n".to_vec(),
        "the number counts launches, so the fourth stamp is job 5"
    );
}
