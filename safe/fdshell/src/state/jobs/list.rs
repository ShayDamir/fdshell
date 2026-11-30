// mutants: -C --lib -- -E 'test(/^state::jobs::list::/)'

//! The `jobs` builtin's snapshot of both tables (task #675): one row per job,
//! ordered by launch, each with its state **computed at list time** — never a
//! stored bit, so the states the epic has not written yet are cheap. A child
//! module sees its parent's privates, so the tables stay private to `Jobs`
//! (the module doc above keeps that rule).

use super::Jobs;
use crate::error::cmd::CmdError;
use crate::task::Task;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::poll::{POLLIN, PollFd};

/// One listed job: the name of a named-table job (`None` for a plain-`&` one),
/// the child pid, the command text exactly as its creation site recorded it, the
/// launch stamp `Jobs` owns, and the state computed at list time.
pub(crate) struct JobRow {
    pub(crate) name: Option<ShortCStr>,
    pub(crate) pid: sys::Pid,
    pub(crate) cmd: ShortCStr,
    pub(crate) launch_seq: u64,
    pub(crate) state: JobState,
}

/// The three states a row can carry, all computed at list time (the epic's rule:
/// never a stored bit) — the pidfd poll answers `Terminated`, the stop-aware probe
/// answers `Stopped`, and a live job neither poll nor probe reports is `Running`.
#[derive(Debug, PartialEq)]
pub(crate) enum JobState {
    Running,
    Stopped,
    Terminated,
}

impl Jobs {
    /// Snapshot both tables in ascending launch order — the order `+`/`-` mark
    /// — with every state computed by a zero-timeout poll of the job's pidfd.
    pub(crate) fn list(&self) -> Result<Vec<JobRow>, Report<CmdError>> {
        let mut rows = Vec::new();
        for (name, task) in &self.named {
            rows.push(row(Some(name.clone()), task)?);
        }
        for task in &self.anon {
            rows.push(row(None, task)?);
        }
        rows.sort_by_key(|row| row.launch_seq);
        Ok(rows)
    }
}

/// One row, read from a task of either table. A live job is asked both questions;
/// an exited one needs no probe, because probing it would reap it (LESSONS:
/// "Report-then-forget removal must reap" — the reap belongs to the report).
fn row(name: Option<ShortCStr>, task: &Task) -> Result<JobRow, Report<CmdError>> {
    if poll_terminated(&task.pidfd)? {
        return Ok(JobRow {
            name,
            pid: task.child_pid,
            cmd: task.cmd.clone(),
            launch_seq: task.launch_seq,
            state: JobState::Terminated,
        });
    }
    let state = if stopped(&task.pidfd)? {
        JobState::Stopped
    } else {
        JobState::Running
    };
    Ok(JobRow {
        name,
        pid: task.child_pid,
        cmd: task.cmd.clone(),
        launch_seq: task.launch_seq,
        state,
    })
}

/// `true` when the stop-aware probe reports this job stopped. The probe **consumes**
/// the change it reports (pinned by `unsafe/sys/tests/kill.rs`), so a second listing of
/// the same stop answers `false` — a divergence from bash, which remembers, and the reason
/// a stop the shell already reported at the prompt (`postlaunch/job_control.rs`) lists as
/// `Running`.
fn stopped(pidfd: &sys::LocalFd) -> Result<bool, Report<CmdError>> {
    let pending = pidfd.poll_stop_or_exit().change_context(CmdError::Never)?;
    Ok(matches!(
        pending,
        Some(sys::siginfo::WaitStatus::Stopped(_))
    ))
}

/// `true` when the process behind `pidfd` has exited: a pidfd turns readable at
/// that moment, so a zero-timeout poll answers the state without waiting. A
/// handled signal answers `EINTR`, and at timeout zero the retry costs no time;
/// no other errno is reachable from this call, so it is the `Never` path
/// (STYLE §4.10, the `intercept/read/io.rs` rule).
fn poll_terminated(pidfd: &sys::LocalFd) -> Result<bool, Report<CmdError>> {
    let mut fds = [PollFd::new(pidfd.as_raw(), POLLIN)];
    loop {
        match sys::poll::poll(&mut fds, 0) {
            Ok(0) => return Ok(false),
            Ok(_) => return Ok(true),
            Err(err) => {
                if matches!(err.errno(), sys::errno::EINTR) {
                    continue;
                }
                return Err(Report::new(err).change_context(CmdError::Never));
            }
        }
    }
}

#[cfg(test)]
mod tests;
