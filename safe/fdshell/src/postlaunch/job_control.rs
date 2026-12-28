// mutants: --include-test fdshell --include-test pipeline --include-test pipestatus --include-test job_control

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
use crate::launch::LaunchOutcome;
use crate::parse::CommandLine;
use crate::state::ShellState;
use sys::ScriptText;
use sys::siginfo::WaitStatus;

mod stop;

/// The wait `finish_cmd` performs, with the mode deciding which one: this module's
/// stop-aware wait with the terminal handed over, or the plain exit-only wait every
/// off-job-control caller has always used. The predicate is `job_control`'s and its data
/// is the seeded interactive flag; what comes back is the same shape either way, so
/// `finish_cmd`'s handling of the last arg, the reports and the captures is unchanged.
// #[gamma::skip(try.propagate_to_unwrap, reason = "the pidfd wait cannot fail on a live child in a test; no failure is injectable", tag = "unreachable")]
pub(crate) fn finish_the_wait(
    cmdline: CommandLine,
    text: &ScriptText,
    outcome: LaunchOutcome,
    state: &mut ShellState,
) -> Result<Finished, Report<LaunchError>> {
    if !state.job_control(&sys::env::getpid()) {
        let (status, times) = outcome
            .pidfd
            .wait_pidfd_rusage()
            .change_context(LaunchError::Fork)?;
        return Ok((
            status,
            times,
            outcome.capture_fd,
            outcome.report_fd,
            outcome.child_pid,
            cmdline.captures,
        ));
    }
    finish_the_job(cmdline, text, outcome, state)
}

/// What `finish_cmd` asks for: hand over, wait stop-or-exit, report a stop, reclaim, and
/// give back the status with whatever the capture handling is meant to see. A reported stop
/// keeps its pidfd, its capture channel, its report channel and its captures in the table
/// (`stop::record_and_report`), so it gives back nothing; an exit gives back everything
/// it came with.
// #[gamma::skip(try.propagate_to_unwrap, reason = "the stop-or-exit wait and the stop report cannot fail on a live child in a test; no failure is injectable", tag = "unreachable")]
pub(crate) fn finish_the_job(
    cmdline: CommandLine,
    text: &ScriptText,
    outcome: LaunchOutcome,
    state: &mut ShellState,
) -> Result<Finished, Report<LaunchError>> {
    let (child_pid, capture_fd, report_fd) =
        (outcome.child_pid, outcome.capture_fd, outcome.report_fd);
    state.hand_over(&crate::job_control::job_group(&child_pid));
    let (status, times) = outcome
        .pidfd
        .wait_stop_or_exit_rusage()
        .change_context(LaunchError::Fork)?;
    if !matches!(status, WaitStatus::Stopped(_)) {
        state.reclaim();
        return Ok((
            status,
            times,
            capture_fd,
            report_fd,
            child_pid,
            cmdline.captures,
        ));
    }
    stop::record_and_report(
        cmdline,
        text,
        outcome.pidfd,
        capture_fd,
        report_fd,
        child_pid,
        state,
    )?;
    Ok((status, times, None, None, child_pid, Vec::new()))
}
