#![allow(clippy::unwrap_used)]

//! `fg` off job control (task #18): like `bg`, the command belongs to the shell that has
//! job control, and a non-interactive run has none — bash answers `no job control` at rc 1
//! for every operand shape (measured, plan §2) and fdshell answers its own line at the same
//! rc, the run aborting there through the error channel.
//!
//! The interactive half — the command line printed for a job brought forward, the run with
//! the terminal, the no-jobs answer — is pinned in `tests/job_control.rs`, where the pty
//! gives the shell job control.
//!
//! Task #683 adds the jobspec matrix through `fg` (every form announcing the job it means,
//! the ambiguous match, the default operand with a suspended job in the list), each row
//! measured against bash 5.3.20 on this host (2026-12-03) in the same shape it runs.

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
/// period). The same bound `tests/bg.rs` uses; the two files share no helper today.
const WAIT_STOPPED_TRIES: u32 = 100;

/// The script fragment that waits until the kernel has really stopped the job `pid`
/// names. `kill -STOP` only queues the signal, and fdshell's job state is a
/// `waitid(WUNTRACED|WNOHANG)` probe that **consumes** the pending stop
/// (`unsafe/sys/src/localfd/wait_pidfd.rs::poll_stop_or_exit`,
/// `safe/fdshell/src/state/jobs/list.rs::stopped`), so the row's `fg` must run only
/// once the stop has landed, or the state it reads is `Running` and the row pins
/// something else. A fixed sleep is the wall-clock assumption that fails on a loaded
/// host; this reads the kernel's own task state instead, and stays bounded so a row
/// whose job died first still fails at its assertion.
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
fn fg_off_job_control_is_reported_at_rc_1() {
    let out = run("fg");
    assert_eq!(rc(&out), 1, "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains("fg: no job control"),
        "stderr={}",
        stderr(&out)
    );
}

/// An operand does not change the answer, whatever form it is: the gate answers before the
/// job table is read. bash measures the same for a job ID, for the default job's form, and
/// for a bare pid (its own rule insists on the `%`, and it says so in a warning line first).
#[test]
fn fg_with_an_operand_off_job_control_is_the_same_answer() {
    for script in [
        "sleep 2 & fg %1",
        "sleep 2 & fg %+",
        "sleep 2 & fg 12345",
        "sleep 2 & fg %sleep",
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 1, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stderr(&out).contains("fg: no job control"),
            "`{script}`: stderr={}",
            stderr(&out)
        );
    }
}

/// The no-operand and unknown-operand shapes with the monitor bit on (task #684): the
/// gate opens and the resolver answers — `current` for the no-operand row, the word named
/// for `%99`, and a bare pid as fdshell's own handle. bash measures the same rc 1 for
/// every row (its lines are the same words unquoted, and for the bare pid it insists on
/// the `%` with a warning first — the divergence README records); fdshell answers its own
/// line and the run ends there through the error channel.
#[test]
fn fg_with_monitor_on_answers_through_the_resolver_at_rc_1() {
    for (script, needle) in [
        ("set -m; fg", "fg: 'current': no such job"),
        ("set -m; fg %99", "fg: '%99': no such job"),
        ("set -m; fg 12345", "fg: '12345': no such job"),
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

/// An operand that names a live job is answered for real: `fg` announces the job with its
/// **command line** and runs it to completion, rc 0 — measured against bash in this same
/// shape (the announcement and the rc are what both shells agree on; the jobs are
/// half-second ones because the row waits for the one it names).
#[test]
fn fg_with_monitor_on_runs_the_job_it_names() {
    for script in [
        "set -m; sleep 0.5 & fg %1; echo rc=$?",
        "set -m; sleep 0.5 & fg %+; echo rc=$?",
        "set -m; sleep 0.5 & fg %sleep; echo rc=$?",
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 0, "`{script}`: stderr={}", stderr(&out));
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("sleep 0.5"),
            "`{script}`: the announcement is the job's command line: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

/// XCU's removal, `fg`'s half (task #681): `fg` removes the job it waited for from the
/// list known in the shell when it terminates. Measured against bash 5.3.20 on this host
/// (2026-12-03): the announcement line, then `rc=0`, and `jobs` prints **nothing** — the
/// run ends at rc 0. fdshell before the change printed `[pid] + Terminated sleep 0.5` and
/// **failed** — the listing's report-then-forget reap answered `ECHILD` for the child
/// `fg`'s own wait had already taken (`jobs_cmd.rs` → `task/reap.rs`) — aborting the run
/// at rc 1; with the removal in `fg` the answer is the measured shape (the announcement
/// rides fdshell's report channel, stdout, and nothing is re-announced — the status is
/// `$?` only, the prompt boundary's rule for a death the shell has already waited for).
#[test]
fn fg_forgets_the_job_it_waited_for() {
    let out = run("set -m; sleep 0.5 & fg; jobs; echo rc=$?");
    assert_eq!(
        rc(&out),
        0,
        "the run completes at 0, as bash measures: stderr={}",
        stderr(&out)
    );
    let stdout = stdout(&out);
    assert!(
        stdout.contains("sleep 0.5"),
        "the announcement of the job `fg` ran lands first: {stdout}"
    );
    assert!(
        !stdout.contains("Terminated"),
        "the job is gone from the list `jobs` knows: {stdout}"
    );
    assert!(stdout.contains("rc=0"), "the run was not aborted: {stdout}");
}

/// The resolver twin of the same pin: the operand shape changes nothing — `fg %sleep`
/// picks the same job through the shared resolver (#678) and the same XCU removal closes
/// the run. Measured against bash in the same shape: announcement, then `rc=0`, `jobs`
/// silent, run rc 0 (2026-12-03).
#[test]
fn fg_forgets_the_job_the_operand_names() {
    let out = run("set -m; sleep 0.5 & fg %sleep; jobs; echo rc=$?");
    assert_eq!(
        rc(&out),
        0,
        "the run completes at 0, as bash measures: stderr={}",
        stderr(&out)
    );
    let stdout = stdout(&out);
    assert!(
        stdout.contains("sleep 0.5"),
        "the announcement of the named job lands first: {stdout}"
    );
    assert!(
        !stdout.contains("Terminated"),
        "the job is gone from the list `jobs` knows: {stdout}"
    );
    assert!(stdout.contains("rc=0"), "the run was not aborted: {stdout}");
}

/// Every form of the shared resolver, run through `fg` end to end: two live jobs whose
/// command lines differ, and the announcement names the job the form means — `%%`/`%+`
/// answer the newest launch, `%-` the launch before it, `%n` is the launch stamp read from
/// 1, `%str` and `%?str` match the stored text (their pairs are shaped so each form names
/// exactly one job), and fdshell's own handles answer the jobs their tables actually own —
/// `&name` is fdshell-only (bash cannot parse the named launch). Measured against bash
/// 5.3.20 on this host (2026-12-03) in this shape: every `%` form announces the same job
/// fdshell does, and the run ends at rc 0; the bare-pid handle is the existing resolver
/// row's (bash insists on the `%` and warns). The existing rows cover `%1`, `%+` and
/// `%sleep` over a single job; here every form runs against two jobs, each its own sub-run.
#[test]
fn every_jobspec_form_brought_forward_is_announced_by_its_command_line() {
    for (script, needle) in [
        (
            "set -m; sleep 0.4 & sleep 0.9 & fg %%; echo rc=$?",
            "sleep 0.9",
        ),
        (
            "set -m; sleep 0.4 & sleep 0.9 & fg %+; echo rc=$?",
            "sleep 0.9",
        ),
        (
            "set -m; sleep 0.4 & sleep 0.9 & fg %-; echo rc=$?",
            "sleep 0.4",
        ),
        (
            "set -m; sleep 0.4 & sleep 0.9 & fg %1; echo rc=$?",
            "sleep 0.4",
        ),
        (
            "set -m; sleep 0.4 & sleep 0.9 & fg %2; echo rc=$?",
            "sleep 0.9",
        ),
        (
            "set -m; sh -c 'sleep 0.4' & sleep 0.9 & fg %sleep; echo rc=$?",
            "sleep 0.9",
        ),
        (
            "set -m; sleep 0.4 & sh -c 'sleep 0.4' & fg %?sh; echo rc=$?",
            "sh -c 'sleep 0.4'",
        ),
        (
            "set -m; sleep 0.9 &>&job; fg '&job'; echo rc=$?",
            "sleep 0.9 &>&job",
        ),
    ] {
        let out = run(script);
        assert_eq!(rc(&out), 0, "`{script}`: stderr={}", stderr(&out));
        assert!(
            stdout(&out).contains(needle),
            "`{script}`: the announcement names the job the form means: {}",
            stdout(&out)
        );
    }
}

/// Two jobs share a command prefix, so the `%str` form matches more than one and the match
/// is the user's error. fdshell says one actionable line at bash's rc 1 and the run aborts
/// there (the error-channel family README task #677 and #678 record); bash says its own one
/// line (`fg: sleep: ambiguous job spec`, unquoted — measured 2026-12-03) and **carries on**,
/// the builtin's status 1 landing in the next command's `$?` at script rc 0. The `jobs` twin
/// of this row is the file that splits the ambiguity into two lines; through `fg` bash keeps
/// it to one, which is why this measured the twin instead of trusting the `jobs` shape.
#[test]
fn an_ambiguous_match_through_fg_is_one_line_at_bashs_rc() {
    let out = run("set -m; sleep 0.4 & sleep 0.9 & fg %sleep; echo after rc=$?");
    assert_eq!(
        rc(&out),
        1,
        "the ambiguity is reported at bash's rc: stderr={}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("fg: '%sleep': ambiguous job specification"),
        "the variant's own text: {}",
        stderr(&out)
    );
    assert_eq!(stdout(&out), "", "the run aborted before `after`");
}

/// The default operand (no argument) with a **suspended** job in the list: XBD's current-job
/// sentences give a suspended job the current slot, and neither shell applies that sentence
/// off a prompt — both answer the newest launch (measured against bash 5.3.20 on this host,
/// 2026-12-03: bash announces `sleep 0.9` too, because its status display answers the stale
/// status until its prompt notices the change; fdshell's resolver reads the launch stamp).
/// The shells part exactly where bash has already **noticed** a stop — its prompt rule then
/// puts the current slot on the stopped job (the pty rows' shape) — while fdshell's answer
/// stays the launch stamp either way. The announcement names which job ran, so the row pins
/// it, at the rc both shells measure. The row waits for the kernel's stop to land
/// before it asks the shell about the job ([`until_stopped`]), and the stopped job
/// sleeps long enough that the wait cannot outlive it.
#[test]
fn the_default_operand_answers_the_newest_launch_bash_measures_too() {
    let out = run(&format!(
        "set -m; sleep 1.5 & a=$!; sleep 0.9 & sleep 0.2; kill -STOP $a; {}fg; echo rc=$?; kill -CONT $a",
        until_stopped("a")
    ));
    assert_eq!(
        rc(&out),
        0,
        "`fg` runs the job it named to completion: stderr={}",
        stderr(&out)
    );
    let stdout = stdout(&out);
    assert!(
        stdout.contains("sleep 0.9"),
        "the announcement is the newest launch's command line, as bash measures \
         in this shape — XBD's suspended-job priority moves neither shell here: {stdout}"
    );
    assert!(stdout.contains("rc=0"), "the run completed: {stdout}");
}
