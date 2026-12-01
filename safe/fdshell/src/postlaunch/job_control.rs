// mutants: -C --lib -C --test -C pipeline -C --test -C pipestatus -C --test -C job_control -- -E 'test(/^postlaunch::/) | binary(pipeline) | binary(pipestatus) | binary(job_control)'

//! The foreground wait, and the job-control half of it that decides which wait runs
//! (task #18): under job control the terminal goes to
//! the job's own group for the duration, the wait is stop-aware, and a **stop is reported**
//! — bash's report moment for a job it ran in the foreground. The job is recorded in the
//! table so `jobs` can list it, the line is the report shape `jobs` renders with the
//! `Stopped` word, and the shell takes the terminal back before it continues with the stop
//! as the command's status (`$?` = 128 + the stopping signal, the mapping `siginfo` pins).
//! An exit hands the usual parts back so `finish_cmd`'s capture handling runs unchanged.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use super::Finished;
use crate::error::launch::LaunchError;
use crate::intercept::jobs_cmd::format;
use crate::launch::LaunchOutcome;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::state::jobs::list::{JobRow, JobState};
use crate::state::jobs::spec;
use crate::task;
use sys::ScriptText;
use sys::siginfo::WaitStatus;

/// The wait `finish_cmd` performs, with the mode deciding which one: this module's
/// stop-aware wait with the terminal handed over, or the plain exit-only wait every
/// off-job-control caller has always used. The predicate is `job_control`'s and its data
/// is the seeded interactive flag; what comes back is the same shape either way, so
/// `finish_cmd`'s handling of the last arg, the reports and the captures is unchanged.
pub(crate) fn finish_the_wait(
    cmdline: CommandLine,
    text: &ScriptText,
    outcome: LaunchOutcome,
    state: &mut ShellState,
) -> Result<Finished, Report<LaunchError>> {
    if !crate::job_control::job_control(state, &sys::env::getpid()) {
        let (status, times) = outcome
            .pidfd
            .wait_pidfd_rusage()
            .change_context(LaunchError::Fork)?;
        return Ok((
            status,
            times,
            outcome.capture_fd,
            outcome.child_pid,
            cmdline.captures,
        ));
    }
    finish_the_job(cmdline, text, outcome, state)
}

/// What `finish_cmd` asks for: hand over, wait stop-or-exit, report a stop, reclaim, and
/// give back the status with whatever the capture handling is meant to see. A reported stop
/// keeps its pidfd, its capture channel and its captures in the table, so it gives back
/// nothing; an exit gives back everything it came with.
pub(crate) fn finish_the_job(
    cmdline: CommandLine,
    text: &ScriptText,
    outcome: LaunchOutcome,
    state: &mut ShellState,
) -> Result<Finished, Report<LaunchError>> {
    let child_pid = outcome.child_pid;
    let capture_fd = outcome.capture_fd;
    crate::job_control::hand_over(state, &crate::job_control::job_group(&child_pid));
    let (status, times) = outcome
        .pidfd
        .wait_stop_or_exit_rusage()
        .change_context(LaunchError::Fork)?;
    if !matches!(status, WaitStatus::Stopped(_)) {
        crate::job_control::reclaim(state);
        return Ok((status, times, capture_fd, child_pid, cmdline.captures));
    }
    record_and_report(cmdline, text, outcome.pidfd, capture_fd, child_pid, state)?;
    Ok((status, times, None, child_pid, Vec::new()))
}

/// The stop's two effects: the job joins the table — its pidfd comes along, and so does
/// whatever capture channel and captures it was launched with, to be closed out when the job
/// really finishes — and the prompt reports it. **The terminal comes back first**, before the
/// report's bytes: the shell is the job's group's rival for the terminal at this moment, and a
/// background group's write is policed with `SIGTTOU` (measured 2026-11-30: writing first gets
/// the bytes onto the wire and stops the shell on the way to its own report). bash reports from
/// the same moment; only the order is ours.
fn record_and_report(
    cmdline: CommandLine,
    text: &ScriptText,
    pidfd: sys::LocalFd,
    capture_fd: Option<sys::LocalFd>,
    child_pid: sys::Pid,
    state: &mut ShellState,
) -> Result<(), Report<LaunchError>> {
    state.jobs.push_anon(task::Task {
        pidfd,
        capture_fd,
        child_pid,
        captures: cmdline.captures,
        cmd: text.data.clone(),
        // The launch number is stamped by `Jobs` at insert.
        launch_seq: 0,
    });
    let row = JobRow {
        name: None,
        pid: child_pid,
        cmd: text.data.clone(),
        launch_seq: 0,
        state: JobState::Stopped,
    };
    // The job just recorded is the most recent launch, so it carries `+` (the marker rule
    // `jobs` pins); the report line is the plain shape, without the `-l` column.
    let count = state.jobs.named_len() + state.jobs.anon_len();
    let marker = spec::marker_at(count, count - 1);
    let line = format::render(&row, marker, false).change_context(LaunchError::Never)?;
    crate::job_control::reclaim(state);
    sys::OUT
        .write_all(&line)
        .change_context(LaunchError::ReportWriteFailed)?;
    Ok(())
}
