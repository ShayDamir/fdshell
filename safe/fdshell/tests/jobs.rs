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
//!
//! Task #676 added the two options: `-p` prints one pid per line for every job of
//! both tables and consumes nothing, `-l` is the report line with the process-group
//! column — which prints the pid, since fdshell has no process groups — and
//! consumption follows the format, so the pid list leaves the table alone. The
//! pids themselves stay unpinned (they are children); what is pinned is which
//! listing each shape produces and what it leaves behind.
//!
//! Task #677 adds the cross-cutting rows: a listing whose markers move across a
//! removal over **both** tables, and what `wait` and `waitpid` answer for a job an
//! earlier listing reported and forgot. All three were measured against bash 5.3.9
//! before pinning, and where the models part — the job slot, and the answer `wait`
//! gives for a job its own listing already reported — the row pins fdshell's answer
//! and says which measurement it came from.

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

/// The fields of one printed line: the job slot (a task name or a pid), the
/// marker (`+`, `-`, or the plain space the template gives an older row), the
/// process-group column (`-l` only, empty on the plain template — fdshell prints
/// the pid there), the state word and the command column.
#[derive(Debug)]
struct Row {
    slot: String,
    marker: char,
    pgid: String,
    state: String,
    cmd: String,
}

fn parse(line: &str) -> Row {
    let bytes = line.as_bytes();
    let close = bytes.iter().position(|b| *b == b']').unwrap();
    let marker = bytes[close + 2] as char;
    let tail = &line[close + 4..];
    // The state word tells the two shapes apart: only `-l` puts the pid column in
    // front of it, and the command column is the rest of the line either way.
    let (pgid, rest) = match tail.split_once(' ') {
        Some((field, rest)) if !is_state(field) => (field.to_string(), rest),
        _ => (String::new(), tail),
    };
    let (state, cmd) = rest.split_once(' ').unwrap();
    Row {
        slot: line[..close].trim_start_matches('[').to_string(),
        marker,
        pgid,
        state: state.to_string(),
        cmd: cmd.to_string(),
    }
}

fn is_state(field: &str) -> bool {
    field == "Running" || field == "Terminated"
}

/// The printed lines, in the order they came (the listing is deterministic).
fn rows(out: &std::process::Output) -> Vec<String> {
    stdout(out).lines().map(str::to_string).collect()
}

/// A line of the pid-list shape: the pid alone, nothing else.
fn is_pid(line: &str) -> bool {
    !line.is_empty() && line.chars().all(|c| c.is_ascii_digit())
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

/// The same write failure on the `-p` path: one write site, one error, one rc —
/// the shape of the line does not soften a failed write (and this row is the pin
/// that kills the mutant of the pid list's own write).
#[test]
fn a_failing_write_on_the_pid_list_is_reported() {
    let out = run("sleep 0.3 &\nsleep 0.8\njobs -p >/dev/full\n");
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

/// `-p` covers **both** tables, running and terminated jobs alike, one pid per
/// line, in the launch order — POSIX's only portable use for finding a job's
/// process group. The follow-up `-l` report names each pid's job through its own
/// command column, so the order is pinned without pinning a pid value (bash
/// measures the same shape, its padded columns aside — README task #677); `wait;`
/// reaps the job that is still running at list time.
#[test]
fn the_pid_list_covers_both_tables_in_launch_order() {
    let out = run("sleep 2 &\ntrue &>&n1\nsleep 0.4 &\nsleep 0.9\njobs -p\njobs -l\nwait;\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 6, "three pids, then the report: {lines:?}");
    for line in lines.iter().take(3) {
        assert!(is_pid(line), "one pid per line: {line:?}");
    }
    let running = parse(&lines[3]);
    assert_eq!((running.marker, running.state.as_str()), (' ', "Running"));
    assert_eq!(running.cmd, "sleep 2");
    let named = parse(&lines[4]);
    assert_eq!((named.marker, named.state.as_str()), ('-', "Terminated"));
    assert_eq!(named.slot, "n1", "the slot keeps the task name");
    assert_eq!(named.cmd, "true &>&n1");
    let last = parse(&lines[5]);
    assert_eq!((last.marker, last.state.as_str()), ('+', "Terminated"));
    assert_eq!(last.cmd, "sleep 0.4");
    assert!(is_pid(&last.slot), "a nameless slot is the pid");
    // The column prints the pid of the job the line names, and it is exactly what
    // `-p` printed for it — the same three pids, in the same order.
    assert_eq!(
        (
            running.pgid.as_str(),
            named.pgid.as_str(),
            last.pgid.as_str()
        ),
        (lines[0].as_str(), lines[1].as_str(), lines[2].as_str())
    );
    assert_eq!(running.slot, lines[0], "slot and column agree on a pid");
    assert_eq!(last.slot, lines[2]);
}

/// `-p` does not consume: bash measures the following default listing still
/// reporting (and then forgetting) the same job, and fdshell follows — the pid list
/// prints no state word, so it reports nothing and the report format is the only
/// one that forgets.
#[test]
fn the_pid_list_does_not_consume() {
    let out = run("sleep 0.3 &\nsleep 0.7\njobs -p\njobs\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(
        lines.len(),
        2,
        "the pid, the report, then silence: {lines:?}"
    );
    assert!(is_pid(&lines[0]), "the pid line: {:?}", lines[0]);
    let row = parse(&lines[1]);
    assert_eq!(row.marker, '+');
    assert_eq!(row.state, "Terminated");
    assert_eq!(row.cmd, "sleep 0.3");
    assert_eq!(row.pgid, "", "the default template has no column");
    assert_eq!(row.slot, lines[0], "the anon slot is that same pid");
}

/// `-l` prints the state word, so it **is** a report and it reports-then-forgets
/// (measured against bash). The named row keeps its task name in the job slot and
/// carries the pid in the process-group column, because fdshell has no process
/// groups — the documented divergence README task #677 records.
#[test]
fn the_pid_column_reports_and_forgets() {
    let out = run("true &>&job\nsleep 0.5\njobs -l\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 1, "the report, then silence: {lines:?}");
    let row = parse(&lines[0]);
    assert_eq!(row.slot, "job");
    assert_eq!(row.marker, '+');
    assert!(is_pid(&row.pgid), "the column prints the pid: {row:?}");
    assert_eq!(row.state, "Terminated");
    assert_eq!(row.cmd, "true &>&job");
}

/// Inside a cluster the **last** flag seen still picks the shape, and consumption
/// follows the shape (both cells measured against bash): `-pl` is the report with
/// the column and it consumes, `-lp` is a pid line and it does not.
#[test]
fn the_last_flag_of_a_cluster_picks_the_shape() {
    let out = run("sleep 0.3 &\nsleep 0.7\njobs -pl\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 1, "the report, then silence: {lines:?}");
    let row = parse(&lines[0]);
    assert!(is_pid(&row.pgid), "the column is on: {row:?}");
    assert_eq!(
        (row.marker, row.state.as_str(), row.cmd.as_str()),
        ('+', "Terminated", "sleep 0.3")
    );
    let out = run("sleep 0.3 &\nsleep 0.7\njobs -lp\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 2, "the pid, then the report: {lines:?}");
    assert!(is_pid(&lines[0]), "the pid line: {:?}", lines[0]);
    let row = parse(&lines[1]);
    assert_eq!(row.pgid, "", "the report that follows has no column");
    assert_eq!(
        (row.marker, row.state.as_str(), row.cmd.as_str()),
        ('+', "Terminated", "sleep 0.3")
    );
}

/// As separate words the same rule holds (measured against bash): the last flag
/// seen picks the shape, so `-p -l` reports with the column and consumes, while
/// `-l -p` prints the pid alone and leaves the job for the report that follows.
#[test]
fn the_last_flag_across_words_picks_the_shape() {
    let out = run("sleep 0.3 &\nsleep 0.7\njobs -p -l\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 1, "the report, then silence: {lines:?}");
    let row = parse(&lines[0]);
    assert!(is_pid(&row.pgid), "the column is on: {row:?}");
    assert_eq!(
        (row.marker, row.state.as_str(), row.cmd.as_str()),
        ('+', "Terminated", "sleep 0.3")
    );
    let out = run("sleep 0.3 &\nsleep 0.7\njobs -l -p\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 2, "the pid, then the report: {lines:?}");
    assert!(is_pid(&lines[0]), "the pid line: {:?}", lines[0]);
    let row = parse(&lines[1]);
    assert_eq!(row.pgid, "", "the report that follows has no column");
    assert_eq!(
        (row.marker, row.state.as_str(), row.cmd.as_str()),
        ('+', "Terminated", "sleep 0.3")
    );
}

/// An empty table is silent for both flags at rc 0, exactly as bash measures it
/// (the plain form is pinned by `an_empty_table_prints_nothing`).
#[test]
fn an_empty_table_stays_silent_for_both_flags() {
    let out = run("jobs -p\njobs -l\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "");
    assert_eq!(stderr(&out), "");
}

/// `-p` then `wait`: the pid is printed, `wait` reaps it silently at rc 0, and the
/// listing after `wait` is **silent**, because `wait` drains both tables (the #326
/// rule, LESSONS: "POSIX `wait` with no operands returns 0, whatever the reaped jobs exited with").
/// bash measures the third step differently — its `wait` leaves the job in the
/// list, so its following `jobs` still reports the termination — and README task
/// #677 records that divergence family.
#[test]
fn wait_drains_the_table_the_pid_list_just_printed() {
    let out = run("sleep 0.3 &\nsleep 0.7\njobs -p\nwait;\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 1, "the pid is the last thing said: {lines:?}");
    assert!(is_pid(&lines[0]), "the pid line: {:?}", lines[0]);
}

/// Marker movement across a removal, over **both** tables at once. Launch order:
/// the named survivor `sleep 2 &>&keep` (oldest, so the plain space), the anon
/// `sleep 0.3 &` (`-`), the named `true &>&drop` (`+`). The first listing reports
/// all three and forgets only the two terminations it reported; the second is the
/// survivor alone, and alone it carries `+` — the markers moved with the removal.
/// bash 5.3.9 measures exactly this shape (its `[1]  Running` row becomes `[1]+
/// Running` after the two `Done` rows `-`/`+` are reported and forgotten), its
/// numbered slots, padded columns and `Done` naming aside. `waitpid &keep` reaps
/// the survivor as the script's last act.
#[test]
fn markers_move_across_a_removal_over_both_tables() {
    let out =
        run("sleep 2 &>&keep\nsleep 0.3 &\ntrue &>&drop\nsleep 0.9\njobs\njobs\nwaitpid &keep\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(
        lines.len(),
        4,
        "three rows, then the survivor alone: {lines:?}"
    );
    assert_eq!(
        lines[0], "[keep]   Running sleep 2 &>&keep",
        "the oldest row gets the plain space"
    );
    let middle = parse(&lines[1]);
    assert!(
        middle.slot.chars().all(|c| c.is_ascii_digit()),
        "the anon slot is the pid: {middle:?}"
    );
    assert_eq!(
        (middle.marker, middle.state.as_str(), middle.cmd.as_str()),
        ('-', "Terminated", "sleep 0.3")
    );
    assert_eq!(lines[2], "[drop] + Terminated true &>&drop");
    assert_eq!(
        lines[3], "[keep] + Running sleep 2 &>&keep",
        "the survivor took the marker of the newest remaining launch"
    );
}

/// What `wait` answers for a job an earlier listing reported and forgot: the
/// report removed it from the table **and** reaped it, so `wait` falls to its
/// not-found rule — rc 1 and the variant's own text (`wait_unknown_pid_errors`) —
/// even though `$!` still holds the pid. bash 5.3.9 agrees the job has left the
/// listing, but its `wait $!` answers the **child's status** (measured: `0` for a
/// clean exit, `3` for `exit 3`), because its pid list keeps the children it forked;
/// only a pid it never forked gets bash's `wait: pid N is not a child of this
/// shell` at 127. The models part on this answer, so the row pins fdshell's rule and
/// README records the measurement.
#[test]
fn wait_can_no_longer_see_the_job_jobs_forgave() {
    let out = run("sleep 0.3 &\nsleep 0.7\njobs\nwait $!\n");
    assert_eq!(rc(&out), 1, "the forgotten job is not there to wait for");
    assert!(
        stderr(&out).contains("task not found"),
        "the variant's own text: {}",
        stderr(&out)
    );
    let lines = rows(&out);
    assert_eq!(
        lines.len(),
        1,
        "the report is the last thing said: {lines:?}"
    );
    let row = parse(&lines[0]);
    assert_eq!(
        (row.marker, row.state.as_str(), row.cmd.as_str()),
        ('+', "Terminated", "sleep 0.3")
    );
}

/// The same table consistency through the **name** handle: the listing reports
/// `[j] + Terminated true &>&j`, forgets it through the reap, and `waitpid &j` —
/// the handle that named the job — answers rc 1 with the "task not found" text
/// (`TaskError::NotFound`, the `waitpid &nope` rule). bash 5.3.9 measures the
/// agreement point the same way: once a report has forgotten a job, waiting for it
/// fails — its `wait %1` says `no such job` at 127. The name handle is fdshell's
/// own, and so is the rc its error rule gives.
#[test]
fn waitpid_answers_not_found_for_a_job_jobs_forgave() {
    let out = run("true &>&j\nsleep 0.5\njobs\nwaitpid &j\n");
    assert_eq!(rc(&out), 1, "the forgotten task is not there to wait for");
    assert!(
        stderr(&out).contains("task not found"),
        "the variant's own text: {}",
        stderr(&out)
    );
    let lines = rows(&out);
    assert_eq!(
        lines.len(),
        1,
        "the report is the last thing said: {lines:?}"
    );
    assert_eq!(lines[0], "[j] + Terminated true &>&j");
}

/// A job_id operand prints **only** its row, and the row keeps the marker the whole
/// snapshot gives it: `%2` of three is the `[second] -` row and `%1` the plain-space
/// one, exactly as bash measures (`[2]-` and `[1]  `) — the marker is a property of
/// the listing, not of the single row printed. Named rows keep their task name in
/// the job slot, so both lines are exact; `wait;` reaps the three sleeps (the
/// background-job pin rule).
#[test]
fn a_job_id_operand_prints_only_that_row() {
    let out =
        run("sleep 2 &>&first\nsleep 2 &>&second\nsleep 2 &>&third\njobs %2\njobs %1\nwait;\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 2, "one line per operand: {lines:?}");
    assert_eq!(
        lines[0], "[second] - Running sleep 2 &>&second",
        "the number form keeps the snapshot's `-`"
    );
    assert_eq!(
        lines[1], "[first]   Running sleep 2 &>&first",
        "and the oldest row its plain space"
    );
}

/// Operands print in **argument order** — `jobs %2 %1` answers job 2 first — and a
/// duplicate operand prints its row twice. bash measures the same two shapes (its
/// rows come out `[2]+` then `[1]-`, and `jobs %1 %1` prints twice while nothing is
/// forgotten); only the template is fdshell's, single spaces and one state word. The
/// duplicate is a divergence only once the job has something to report, and that row
/// is [`a_duplicate_operand_of_a_reported_job_prints_twice`].
#[test]
fn operands_print_in_argument_order_and_a_duplicate_prints_twice() {
    let out = run("sleep 2 &>&first\nsleep 2 &>&second\njobs %2 %1\njobs %1 %1\nwait;\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(
        lines.len(),
        4,
        "two operands, then the duplicate twice: {lines:?}"
    );
    assert_eq!(lines[0], "[second] + Running sleep 2 &>&second");
    assert_eq!(lines[1], "[first] - Running sleep 2 &>&first");
    assert_eq!(lines[2], lines[1], "the duplicate printed again");
    assert_eq!(lines[3], lines[1], "and again");
}

/// Two matches for one `%str` are the user's error. bash says it in two lines
/// (`jobs: sleep: ambiguous job specification`, then `jobs: %sleep: no such job`) at
/// rc 1 and carries on; fdshell says **one** actionable line at the same rc and the
/// run aborts — the error-channel family README task #677 and #678 record. Nothing
/// reaches stdout, and the two sleeps are short so the row needs no `wait`.
#[test]
fn an_ambiguous_operand_is_reported_at_rc_1() {
    let out = run("sleep 0.3 &\nsleep 0.4 &\nsleep 0.9\njobs %sleep\n");
    assert_eq!(
        rc(&out),
        1,
        "the ambiguity is reported, stderr={}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("jobs: '%sleep': ambiguous job specification"),
        "the variant's own text: {}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "", "one line, on stderr only");
}

/// The other user error, a word that matches nothing: bash reports `no such job` at
/// rc 1 and runs the next command (`after`, rc 0); fdshell reports the same wording
/// and its report converts (task #771), so the run continues — both shells end with
/// `after` at rc 0. The command's own status stays 1 (the two failing-write rows
/// above keep their rc because their failing command is the last one).
#[test]
fn an_operand_that_matches_nothing_is_reported_at_rc_1() {
    let out = run("sleep 0.3 &\nsleep 0.6\njobs %9\necho after\n");
    assert_eq!(
        rc(&out),
        0,
        "the no-match is reported and converted, stderr={}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("jobs: '%9': no such job"),
        "the variant's own text: {}",
        stderr(&out)
    );
    assert_eq!(
        stdout(&out),
        "after\n",
        "the converted report lets the run continue"
    );
}

/// Report-then-forget works through an operand too: `jobs %1` prints the termination
/// it reports and the job is gone from the next listing (bash measures `[1]+ Done …`
/// then silence), through the same removal-and-reap as the whole-listing report
/// (LESSONS: "Report-then-forget removal must reap").
#[test]
fn a_report_through_an_operand_forgets_the_job() {
    let out = run("sleep 0.3 &\nsleep 0.7\njobs %1\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(
        lines.len(),
        1,
        "the report through the operand is the last thing said: {lines:?}"
    );
    let row = parse(&lines[0]);
    assert_eq!(
        (row.marker, row.state.as_str(), row.cmd.as_str()),
        ('+', "Terminated", "sleep 0.3")
    );
    assert!(
        !row.slot.is_empty() && row.slot.chars().all(|c| c.is_ascii_digit()),
        "the anon slot is the pid: {row:?}"
    );
}

/// The one place the snapshot rule and bash's per-argument rule part: a duplicate
/// operand for a job whose termination this very run reports. fdshell resolves every
/// operand against the snapshot taken before any removal — the rule tasks #675/#676
/// pinned for the markers — so the row prints **twice**; bash, resolving per
/// argument, prints it once and answers its second `%1` with `no such job` at rc 1
/// (measured). Both agree the job is gone afterwards.
#[test]
fn a_duplicate_operand_of_a_reported_job_prints_twice() {
    let out = run("true &\nsleep 0.7\njobs %1 %1\njobs\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(
        lines.len(),
        2,
        "the same row twice, then silence: {lines:?}"
    );
    assert_eq!(lines[0], lines[1]);
    let row = parse(&lines[0]);
    assert_eq!(
        (row.marker, row.state.as_str(), row.cmd.as_str()),
        ('+', "Terminated", "true")
    );
}

/// `-p` with an operand prints that job's pid alone, in argument order, and consumes
/// nothing — the follow-up `-p` still lists both jobs, because the pid list reports
/// no state word (measured against bash, which prints the one pid and then both).
/// The pids themselves stay unpinned, so the row pins them against each other: the
/// operand's pid is the **last** line of the whole listing, and the middle line is
/// the other job's. `wait;` reaps the sleeps.
#[test]
fn the_pid_list_with_an_operand_prints_only_that_pid() {
    let out = run("sleep 2 &>&first\nsleep 2 &>&second\njobs -p %2\njobs -p\nwait;\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 3, "one pid, then both: {lines:?}");
    for line in &lines {
        assert!(is_pid(line), "a pid line, nothing else: {line:?}");
    }
    assert_eq!(lines[0], lines[2], "the operand's job is the newest launch");
    assert_ne!(lines[0], lines[1], "the two jobs are different children");
}

/// Task #632 (bash 5.3.20 measured 2026-12-15: the named job's own row): the job
/// spec word expands before the resolver reads it, so `jobs %$n` names the job `n`
/// holds — the row the literal spec prints.
#[test]
fn the_job_spec_word_expands_before_the_resolver_reads_it() {
    let literal = run("sleep 2 &>&first\nsleep 2 &>&second\njobs %1\nwait;\n");
    let spelled = run("sleep 2 &>&first\nsleep 2 &>&second\nn=1\njobs %$n\nwait;\n");
    assert_eq!(rc(&literal), 0, "stderr={}", stderr(&literal));
    assert_eq!(rc(&spelled), 0, "stderr={}", stderr(&spelled));
    assert_eq!(
        rows(&literal),
        rows(&spelled),
        "the same one row: {:?}",
        rows(&spelled)
    );
    assert_eq!(rows(&spelled).len(), 1, "one row: {:?}", rows(&spelled));
}

/// The `%` namespace, measured across modules: fd's fd variables own `%name`, and the
/// name here is bound to a real descriptor — `echo` renders its number for a word that
/// goes through the substitution pipeline — yet `jobs %sleep` still answers the
/// **job** whose command begins with `sleep`, exactly as the unbound control does.
/// `jobs` is one of the intercepts that consume raw words (`intercept.rs::handled`),
/// so a bound fd variable cannot steal a job-spec word and quoting is not needed.
/// bash has no such substitution at all, so this row pins fdshell's own rule and
/// LESSONS records it; `wait;` reaps the sleeps.
#[test]
fn a_bound_fd_variable_does_not_steal_the_job_spec_word() {
    let out = run("builtin memfd %>%sleep\nsleep 2 &\necho NAME=[%sleep]\njobs %sleep\nwait;\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(
        lines.len(),
        2,
        "the fd number, then the job's row: {lines:?}"
    );
    let number = lines[0].trim_start_matches("NAME=[").trim_end_matches(']');
    assert!(
        !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()),
        "the name is bound, and `echo` renders its number: {lines:?}"
    );
    let row = parse(&lines[1]);
    assert_eq!(
        (row.marker, row.state.as_str(), row.cmd.as_str()),
        ('+', "Running", "sleep 2"),
        "the job-spec word reached the builtin raw: {row:?}"
    );

    let control = run("sleep 2 &\njobs %sleep\nwait;\n");
    assert_eq!(rc(&control), 0, "stderr={}", stderr(&control));
    let control_lines = rows(&control);
    assert_eq!(
        control_lines.len(),
        1,
        "the same word with an unbound name: {control_lines:?}"
    );
    let control_row = parse(&control_lines[0]);
    assert_eq!(
        (
            control_row.marker,
            control_row.state.as_str(),
            control_row.cmd.as_str()
        ),
        ('+', "Running", "sleep 2"),
        "the binding changed nothing"
    );
}

/// The marker and string forms answer the jobs they mean **end to end** (task #683): `%%` and
/// `%+` answer the newest launch, `%-` the launch before it, `%?str` the unique job whose
/// stored command contains `str` — each operand prints **only its row**, keeping the marker the
/// whole snapshot gives it. bash 5.3.20 measures the same four answers in this shape (2026-12-03:
/// its `[3]+` rows for `%%`/`%+`, `[2]-` for `%-` and the `%?second` twin), numbered slots and
/// padded columns aside — the README's jobs-listing section owns those shapes and the marker rule
/// these rows now pin through the four forms whose only pin was in-process. `wait;` reaps the
/// three sleeps (the background-job pin rule).
#[test]
fn the_marker_and_string_forms_answer_the_jobs_they_mean() {
    let out = run("sleep 2 &>&first\nsleep 2 &>&second\nsleep 2 &>&third\n\
         jobs %%\njobs %+\njobs %-\njobs %?second\nwait;\n");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    let lines = rows(&out);
    assert_eq!(lines.len(), 4, "one line per operand: {lines:?}");
    assert_eq!(
        lines[0], "[third] + Running sleep 2 &>&third",
        "`%%` answers the newest launch"
    );
    assert_eq!(lines[1], lines[0], "`%+` is the same answer");
    assert_eq!(
        lines[2], "[second] - Running sleep 2 &>&second",
        "`%-` answers the launch before it"
    );
    assert_eq!(
        lines[3], lines[2],
        "`%?str` answers the job the string means, marker and all"
    );
}
