#![allow(clippy::unwrap_used)]

//! `bg` off job control (task #18): the command belongs to the shell that has job
//! control, and a non-interactive run has none. bash answers `no job control` at rc 1 for
//! every operand shape (measured, plan §2) and fdshell answers the same line at the same
//! rc — one line, its own wording, the run aborting there through the error channel.
//!
//! The interactive half of the command — the report line for a resumed job, the rc-0
//! report for a job already in the background, the no-jobs answer — is pinned in
//! `tests/job_control.rs`, where the pty gives the shell job control.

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

/// The bound of [`until_stopped`]: tries × step, measured at ~27 ms per try on a
/// 32-core host (a `cut` and a `sleep` fork per try), so 100 tries bound a stalled
/// leg at ~2.7 s — ~100x the 24 ms stop-landing latency measured under a 40-spinner
/// load, and inside every consuming row's kill (the single-script rows at the 10 s
/// period, the 7-script matrix inside its 40 s).
const WAIT_STOPPED_TRIES: u32 = 100;

/// The script fragment that waits until the kernel has really stopped the job `pid`
/// names. `kill -STOP` only queues the signal, and fdshell's job state is a
/// `waitid(WUNTRACED|WNOHANG)` probe that **consumes** the pending stop
/// (`unsafe/sys/src/localfd/wait_pidfd.rs::poll_stop_or_exit`,
/// `safe/fdshell/src/state/jobs/list.rs::stopped`), so the row's `bg`/`fg`/`jobs`
/// must be the first to see it *and* the stop must already have landed when they
/// look. A fixed sleep is the wall-clock assumption that fails on a loaded host
/// (measured: 3/20 and 5/20 misses of the jobspec matrix at 40 spinners, a 24 ms
/// landing against a ~0 gap); this reads the kernel's own task state instead, and
/// stays bounded so a row whose job died first still fails at its assertion.
///
/// `pid` is the script's variable name without its `$`; the fragment expands it.
/// Field 3 of `/proc/<pid>/stat` is the state only while `comm` holds no space —
/// true for `sleep` and `sh`, the commands these rows launch.
/// LESSONS: "The parent-side `setpgid` is the racy one, so a group read back from
/// `/proc` is a probabilistic pin (task #18)"
fn until_stopped(pid: &str) -> String {
    format!(
        "for ((i=0;i<{WAIT_STOPPED_TRIES};i++)); do \
         [ \"$(cut -d' ' -f3 /proc/${pid}/stat 2>/dev/null)\" = T ] && break; \
         sleep 0.02; done;"
    )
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
#[test]
fn every_jobspec_form_that_resumes_a_stopped_job_prints_its_report_line() {
    // The fragment names the job each form stops: rows 3-5 suspend the older launch,
    // the rest the newer one.
    let (wa, wb) = (until_stopped("a"), until_stopped("b"));
    for (script, needle) in [
        (
            format!(
                "set -m; sleep 0.5 & a=$!; sleep 0.8 & b=$!; sleep 0.2; kill -STOP $b; {wb}bg %%; echo rc=$?"
            ),
            "+ sleep 0.8 &",
        ),
        (
            format!(
                "set -m; sleep 0.5 & a=$!; sleep 0.8 & b=$!; sleep 0.2; kill -STOP $b; {wb}bg %+; echo rc=$?"
            ),
            "+ sleep 0.8 &",
        ),
        (
            format!(
                "set -m; sleep 1 & a=$!; sleep 0.8 & b=$!; sleep 0.2; kill -STOP $a; {wa}bg %-; echo rc=$?"
            ),
            "- sleep 1 &",
        ),
        (
            format!(
                "set -m; sleep 1 & a=$!; sleep 0.8 & b=$!; sleep 0.2; kill -STOP $a; {wa}bg %1; echo rc=$?"
            ),
            "- sleep 1 &",
        ),
        (
            format!(
                "set -m; sleep 1 & a=$!; sh -c 'sleep 0.8' & b=$!; sleep 0.2; kill -STOP $a; {wa}bg %sleep; echo rc=$?"
            ),
            "- sleep 1 &",
        ),
        (
            format!(
                "set -m; sleep 0.5 & a=$!; sh -c 'sleep 0.8' & b=$!; sleep 0.2; kill -STOP $b; {wb}bg %?0.8; echo rc=$?"
            ),
            "+ sh -c 'sleep 0.8' &",
        ),
        (
            format!(
                "set -m; sleep 0.5 & a=$!; sleep 0.8 &>&job; b=$!; sleep 0.2; kill -STOP $b; {wb}bg '&job'; echo rc=$?"
            ),
            "[job] + sleep 0.8 &>&job &",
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
/// the only answer: one actionable line at bash's rc 1, the run aborting there. bash answers
/// its own one line (`bg: sleep: ambiguous job spec`, unquoted — measured 2026-12-03) and
/// carries on, the builtin's status 1 landing in the next command's `$?` at script rc 0;
/// `fg`'s twin was measured too, and the `jobs` two-line split is its own recorded shape.
#[test]
fn an_ambiguous_match_through_bg_is_one_line_at_bashs_rc() {
    let out = run("set -m; sleep 0.4 & sleep 0.9 & bg %sleep; echo after rc=$?");
    assert_eq!(
        rc(&out),
        1,
        "the ambiguity is reported at bash's rc: stderr={}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("bg: '%sleep': ambiguous job specification"),
        "the variant's own text: {}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "", "the run aborted before `after`");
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

/// The default operand's twin of the `fg` row: with a suspended job in the list, no operand
/// still means the newest launch on both shells (measured against bash 5.3.20 on this host,
/// 2026-12-03: bash answers `bg: job 2 already in background` — the newest launch, which it
/// resumes neither here nor there in this shape). It is the one place the two shells' answers
/// are **different strings**: fdshell names the word as typed (`current`, the resolver's rule
/// the existing row pins), bash names the job number it has — the recorded no-job-numbers
/// family, now with its fg/bg pin. The rc is what both shells agree on. The row waits for the
/// kernel's stop to land before it asks the shell about the job ([`until_stopped`]), so the
/// already-report is the state's answer and not a queued signal's; the stopped job sleeps long
/// enough that the wait cannot outlive it (a job that died first empties the table and the
/// answer becomes `no such job`).
#[test]
fn the_default_operand_names_the_word_as_typed_where_bash_names_a_number() {
    let out = run(&format!(
        "set -m; sleep 1.5 & a=$!; sleep 0.9 & sleep 0.2; kill -STOP $a; {}bg; echo rc=$?; kill -CONT $a",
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
