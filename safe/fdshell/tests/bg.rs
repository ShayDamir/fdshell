#![allow(clippy::unwrap_used)]

//! `bg` off job control (task #18): the command belongs to the shell that has job
//! control, and a non-interactive run has none. bash answers `no job control` at rc 1 for
//! every operand shape (measured, plan §2) and fdshell answers the same line at the same
//! rc — one line, its own wording, and its report converts (task #771).
//!
//! The interactive half of the command — the report line for a resumed job, the rc-0
//! report for a job already in the background, the no-jobs answer — is pinned in
//! `tests/job_control.rs`, where the pty gives the shell job control.

mod common;
use common::until_stopped;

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

/// No operand, no job control: bash's answer, and fdshell's at bash's rc.
#[test]
fn bg_off_job_control_is_reported_at_rc_1() {
    let out = run("bg");
    assert_eq!(rc(&out), 1, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("bg: no job control"),
        "stderr={}",
        stderr(&out)
    );
}

/// An operand does not change the answer: `bg` is refused before the job table is read
/// (measured against bash, which says the same for `bg %1`).
#[test]
fn bg_with_an_operand_off_job_control_is_the_same_answer() {
    for script in ["sleep 2 & bg", "sleep 2 & bg %1", "sleep 2 & bg %+"] {
        let out = run(script);
        assert_eq!(rc(&out), 1, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stderr(&out).contains("bg: no job control"),
            "`{script}`: stderr={}",
            stderr(&out)
        );
    }
}

/// The no-operand and unknown-operand shapes with the monitor bit on (task #684): the
/// gate opens and the resolver answers — `current` for the no-operand row, the word named
/// for `%99`, a bare pid as fdshell's own handle. bash measures rc 1 for every row (its
/// lines are the same words unquoted, and for the bare pid it insists on the `%` with a
/// warning first — the divergence README records); fdshell answers its own line and the
/// run ends there through the error channel.
#[test]
fn bg_with_monitor_on_answers_through_the_resolver_at_rc_1() {
    for (script, needle) in [
        ("set -m; bg", "bg: 'current': no such job"),
        ("set -m; bg %99", "bg: '%99': no such job"),
        ("set -m; bg 12345", "bg: '12345': no such job"),
        // A bare word is no job-ID form at all, so the rejection is the
        // parse, not the resolver — the command name in its line is the
        // gate's own.
        ("set -m; bg foo", "bg: 'foo': no such job"),
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 1, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stderr(&out).contains(needle),
            "`{script}`: stderr={}",
            stderr(&out)
        );
    }
}

/// A job already in the background gets fdshell's rc-0 report, naming the word as typed
/// (`current` with no operand, the resolver's rule; bash names the job number it has —
/// measured against bash in this shape, and the rc is what both shells agree on, the
/// reason the answer is not the rc-1 error family).
#[test]
fn bg_with_monitor_on_reports_an_already_backgrounded_job_at_rc_0() {
    for (script, needle) in [
        (
            "set -m; sleep 1 & bg; true",
            "bg: job current already in background",
        ),
        (
            "set -m; sleep 1 & bg %1; true",
            "bg: job %1 already in background",
        ),
        (
            "set -m; sleep 1 & bg %+; true",
            "bg: job %+ already in background",
        ),
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 0, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stderr(&out).contains(needle),
            "`{script}`: stderr={}",
            stderr(&out)
        );
    }
}

/// Every form of the resolver that **resumes** a stopped job, end to end: two live jobs, the
/// one the form names stopped (so the answer is the resume shape, not the already-report), and
/// the report line `[<slot>] <marker> <command> &` in fdshell's single-spaced style — the slot
/// and marker rules the listing pins, the shape `bg_cmd/tests.rs` pins in-process — at rc 0.
/// The `%` forms name the same jobs bash names (measured against bash 5.3.20 on this host,
/// 2026-12-03, one sub-run per form); bash's own answer is the already-backgrounded report
/// naming its job number, because off a prompt bash's status display answers the stale status
/// and `bg` never sees the stop — the list-time computation is the recorded divergence, and
/// which job each form means is the fact both shells agree on. `&name` is fdshell's own handle
/// (bash insists on the `%` and warns — the existing resolver rows record it).
///
/// Each row waits for the kernel to have really stopped its job before it asks the
/// shell about it ([`until_stopped`]): without that wait the stop is still only
/// queued when the row's `bg` reads the job's state, the state reads `Running`, and
/// the answer is the already-backgrounded report on **stderr** — the row's needle is
/// absent from stdout (measured 3/20 and 5/20 misses under a 40-spinner load).
/// The stopped job's sleep is sized **10 s** so the poll cannot outlive it: the
/// poll forks `cut` and `sleep` per try, so under full-suite load it measured
/// ~6 s (100 tries), longer than the 0.8–1 s sleeps the rows once carried — the
/// job then exited before `T` was seen and `bg` answered `no such job` (rc 1,
/// task #944). The trailing group kill releases the pipes at once, so the wall
/// cost stays the poll's duration, not the sleep's.
///
/// The trailing `kill -KILL -$a -$b; true` is harness bookkeeping, not part of the
/// pin: a bg job is a forked shell copy that inherits the harness's stdout/stderr
/// pipes and holds them for its whole lifetime, so `.output()` waits for EOF on
/// them and the row's wall cost is the jobs' sleeps, not the script's work (6.3 s
/// quiet, ~99% of it the pipe hold — task #752). The group form ends the whole
/// group at once (each job is its own group leader) and releases the pipes; the
/// pid form leaves the grandchild holding them. A job already reaped makes the
/// kill answer rc 1 on stderr, and the trailing `true` absorbs it — the rc pin
/// stays "the script ran to the end", the answer `echo` always gave.
#[test]
fn every_jobspec_form_that_resumes_a_stopped_job_prints_its_report_line() {
    // The fragment names the job each form stops: rows 3-5 suspend the older launch,
    // the rest the newer one.
    let (wa, wb) = (until_stopped("a"), until_stopped("b"));
    for (script, needle) in [
        (
            format!(
                "set -m; sleep 0.5 & a=$!; sleep 10 & b=$!; sleep 0.2; kill -STOP $b; {wb}bg %%; echo rc=$?; kill -KILL -$a -$b; true"
            ),
            "+ sleep 10 &",
        ),
        (
            format!(
                "set -m; sleep 0.5 & a=$!; sleep 10 & b=$!; sleep 0.2; kill -STOP $b; {wb}bg %+; echo rc=$?; kill -KILL -$a -$b; true"
            ),
            "+ sleep 10 &",
        ),
        (
            format!(
                "set -m; sleep 10 & a=$!; sleep 0.8 & b=$!; sleep 0.2; kill -STOP $a; {wa}bg %-; echo rc=$?; kill -KILL -$a -$b; true"
            ),
            "- sleep 10 &",
        ),
        (
            format!(
                "set -m; sleep 10 & a=$!; sleep 0.8 & b=$!; sleep 0.2; kill -STOP $a; {wa}bg %1; echo rc=$?; kill -KILL -$a -$b; true"
            ),
            "- sleep 10 &",
        ),
        (
            format!(
                "set -m; sleep 10 & a=$!; sh -c 'sleep 0.8' & b=$!; sleep 0.2; kill -STOP $a; {wa}bg %sleep; echo rc=$?; kill -KILL -$a -$b; true"
            ),
            "- sleep 10 &",
        ),
        (
            format!(
                "set -m; sleep 0.5 & a=$!; sh -c 'sleep 10' & b=$!; sleep 0.2; kill -STOP $b; {wb}bg %?10; echo rc=$?; kill -KILL -$a -$b; true"
            ),
            "+ sh -c 'sleep 10' &",
        ),
        (
            format!(
                "set -m; sleep 0.5 & a=$!; sleep 10 &>&job; b=$!; sleep 0.2; kill -STOP $b; {wb}bg '&job'; echo rc=$?; kill -KILL -$a -$b; true"
            ),
            "[job] + sleep 10 &>&job &",
        ),
    ] {
        let out = run(&script);
        assert_eq!(rc(&out), 0, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stdout(&out).contains(needle),
            "`{script}`: the report line for the job the form means: {}",
            stdout(&out)
        );
    }
}

/// The `bg` twin of the `fg` ambiguity row, with both jobs running so the resolver's error is
/// the only answer: one actionable line at bash's rc 1, and the report converts (task #771),
/// so the run continues. bash answers its own one line (`bg: sleep: ambiguous job spec`,
/// unquoted — measured 2026-12-03) and carries on, the builtin's status 1 landing in the
/// next command's `$?` at script rc 0 — both shells answer the same; `fg`'s twin was measured
/// too, and the `jobs` two-line split is its own recorded shape.
#[test]
fn an_ambiguous_match_through_bg_is_one_line_at_bashs_rc() {
    let out = run("set -m; sleep 0.4 & sleep 0.9 & bg %sleep; echo after rc=$?");
    assert_eq!(
        rc(&out),
        0,
        "the ambiguity is reported and converted: stderr={}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("bg: '%sleep': ambiguous job specification"),
        "the variant's own text: {}",
        stderr(&out)
    );
    assert_eq!(
        stdout(&out),
        "after rc=1\n",
        "the converted report lets the run continue"
    );
}

/// The standalone pin that `bg` **leaves the job in the list**: a stopped job, `bg %1`, then
/// `jobs` — the job is still listed (the pty row proves it in passing; `fg`'s removal is the
/// contrast, pinned in `tests/fg.rs`). The job stays listed on both shells (measured against
/// bash 5.3.20 on this host, 2026-12-03: bash answers its already-backgrounded report — its
/// display never saw the stop — and its `jobs` then lists the job it never resumed; fdshell
/// really resumes it — `SIGCONT` to the group — and lists it running). The job sleeps long and
/// gets an explicit `kill -CONT` before `wait` so no load makes the row hang on a job that is
/// still stopped when the list-time answer lands. As in the matrix row, the row waits
/// for the kernel's stop to land before it asks the shell about the job
/// ([`until_stopped`]) — a queued-but-unlanded `kill -STOP` reads `Running` and the
/// resume report never prints.
#[test]
fn the_job_stays_in_the_list_after_bg() {
    let out = run(&format!(
        "set -m\nsleep 3 & a=$!\nsleep 0.3\nkill -STOP $a\n{}\nbg %1\njobs\nkill -CONT $a\nwait;\n",
        until_stopped("a")
    ));
    assert_eq!(
        rc(&out),
        0,
        "`bg` leaves rc 0, as bash measures: stderr={}",
        stderr(&out)
    );
    let stdout = stdout(&out);
    assert!(
        stdout.contains("] + sleep 3 &"),
        "the report line for the resumed job, in fdshell's own shape: {stdout}"
    );
    assert!(
        stdout.contains("] + Running sleep 3"),
        "the job is still listed after `bg`: {stdout}"
    );
}

/// The `bg` twin of the `fg` terminated-job row (task #850): the foreground
/// `sleep 0.5` lets the `sleep 0.1` job die before `bg` runs, and no prompt
/// boundary intervenes, so the job is still listed — bash 5.3.20 answers
/// `bg: job has terminated` at rc 1 (measured 2026-12-29) and carries on, the
/// converted report landing `rc=1` in the next command's `$?` at script rc 0.
/// A `wait` first would drop the row and the resolver's `no such job` would
/// answer instead, as with `fg`.
#[test]
fn bg_on_a_job_that_terminated_on_the_same_line_answers_job_has_terminated() {
    let out = run("set -m; sleep 0.1 & sleep 0.5; bg %1; echo rc=$?");
    assert_eq!(
        rc(&out),
        0,
        "the report converts and the run continues: stderr={}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("bg: job has terminated"),
        "stderr={}",
        stderr(&out)
    );
    assert!(
        !stderr(&out).contains("no such job"),
        "the terminated gate, not the resolver: {}",
        stderr(&out)
    );
    assert!(stdout(&out).contains("rc=1"), "{}", stdout(&out));
}

/// A successful `bg` leaves `$?` at 0 whatever came before it (measured
/// against bash 5.3.20 on this host, 2026-12-29: `rc=0` after a `false`):
/// the rc-0 report is the success family, and the launch's status does not
/// leak through it.
#[test]
fn bg_leaves_zero_in_dollar_question_after_a_failure() {
    let out = run("set -m; false; sleep 1 & bg %1; echo rc=$?");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert!(stdout(&out).contains("rc=0"), "{}", stdout(&out));
}

/// `bg` is traced under `set -x` with its own name (measured against bash
/// 5.3.20 on this host, 2026-12-29: `+ bg %99` before the error; fdshell
/// also traces the enabling `set -x` itself, the divergence `xtrace.rs`
/// records).
#[test]
fn bg_is_traced_with_its_own_name() {
    let out = run("set -x; set -m; bg %99");
    assert_eq!(rc(&out), 1, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("+ bg %99"),
        "the trace line names `bg`: {}",
        stderr(&out)
    );
}

/// A successful `bg` leaves `$?` at 0 even when the command just before it
/// failed: the `false` here runs *after* the launch (the launch itself
/// records status 0, so a failure before it proves nothing), and only
/// `bg`'s own `set_last_exit(0)` answers the `echo`.
#[test]
fn bg_leaves_zero_in_dollar_question_after_a_failure_after_the_launch() {
    let out = run("set -m; sleep 2 & false; bg %1; echo rc=$?");
    assert_eq!(rc(&out), 0, "stderr={}", stderr(&out));
    assert!(stdout(&out).contains("rc=0"), "{}", stdout(&out));
}

/// A capture on `bg` is rejected by the validation wrapper before any job
/// is touched, and the traced wrapper prints the trace first — so the
/// trace line names `bg` (the literal the wrapper is called with). Only
/// the rejection path prints it: a plain `bg` traces through the expanded
/// fields instead, which is why the row pins the capture shape.
#[test]
fn bg_capture_rejection_is_traced_with_its_own_name() {
    let out = run("set -x; set -m; bg %1 %>%fd");
    assert_eq!(rc(&out), 1, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("+ bg %1"),
        "the rejection trace names `bg`: {}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("bg: captures are not supported"),
        "stderr={}",
        stderr(&out)
    );
}

/// The default operand's twin of the `fg` row: with a suspended job in the list, no operand
/// still means the newest launch on both shells (measured against bash 5.3.20 on this host,
/// 2026-12-03: bash answers `bg: job 2 already in background` — the newest launch, which it
/// resumes neither here nor there in this shape). It is the one place the two shells' answers
/// are **different strings**: fdshell names the word as typed (`current`, the resolver's rule
/// the existing row pins), bash names the job number it has — the recorded no-job-numbers
/// family, now with its fg/bg pin. The rc is what both shells agree on. The row waits for the
/// kernel's stop to land before it asks the shell about the job ([`until_stopped`]), so the
/// already-report is the state's answer and not a queued signal's. The stopped job sleeps
/// **10 s** — past the poll's worst measured loaded duration (~6 s, its `cut`/`sleep`
/// forks under full-suite load) — so the wait cannot outlive it (a job that died first
/// empties the table and the answer becomes `no such job`); the trailing group kill
/// releases the pipes at once instead of waiting the sleep out.
#[test]
fn the_default_operand_names_the_word_as_typed_where_bash_names_a_number() {
    let out = run(&format!(
        "set -m; sleep 10 & a=$!; sleep 0.9 & sleep 0.2; kill -STOP $a; {}bg; echo rc=$?; kill -KILL -$a; true",
        until_stopped("a")
    ));
    assert_eq!(
        rc(&out),
        0,
        "the report is not the rc-1 family, as bash measures: stderr={}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("bg: job current already in background"),
        "fdshell names the word as typed where bash names its job number: {}",
        stderr(&out)
    );
}
