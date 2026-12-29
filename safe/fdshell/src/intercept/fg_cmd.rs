// mutants: --include-test fdshell --include-test fg --include-test job_control --include-test xtrace

//! `fg` — bring a job to the foreground (task #18): the shell prints the job's command
//! line, resumes it when it was stopped, hands the terminal to the group the job owns for
//! the duration, and waits it stop-or-exit — the same stop-aware wait the foreground
//! launch runs (`postlaunch/job_control.rs`), so a `^Z` during a `fg`ed job is reported by
//! the same rule and the terminal comes back before the report's bytes. A termination also
//! takes the job out of the tables (XCU's removal — `forget.rs`); a stop keeps the row.
//!
//! The command belongs to the shell that has job control, i.e. the interactive one
//! (`job_control.rs`; `set -m` is task #684). Off job control bash answers `no job
//! control` at rc 1 (measured) and fdshell answers it at the same rc — `tests/fg.rs`.
//!
//! The operands are the shared resolver's (`state/jobs/spec.rs`), so fdshell's two own
//! handles, `&name` and a bare pid, are accepted where bash insists on the `%` — and a
//! word none of the forms is stays the resolver's user error, one line at bash's rc.
//! bash takes the first operand and ignores the rest (measured), so that is what this
//! does; no operand is the default job. The status `fg` leaves in `$?` is the job's own,
//! the mapping `siginfo` pins (`128 + signal` for a stop).

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::state::jobs::list::{JobRow, JobState};
use crate::state::jobs::spec;
use crate::substitute::PercentArm;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

/// The job `fg` can bring forward: anything still alive. A termination is not a job to
/// run: on the same line it died on bash still lists it and answers `job has
/// terminated` at rc 1 (measured), so the gate raises `JobTerminated`; only after a
/// prompt boundary, when the report has forgotten the job, does the resolver's
/// `no such job` answer — pinned in-process here.
pub(crate) fn can_bring_forward(state: &JobState) -> bool {
    !matches!(state, JobState::Terminated)
}

/// `fg [job_id]`: print the command line, run the job with the terminal, and answer its
/// status.
pub(crate) fn run_fg(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin_traced(line, "fg", cmdline, cell)?;
    // The job spec word expands before the resolver reads it (task #632 R1).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)?;
    crate::xtrace::trace(b"fg", &fields, cell);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    if !state.job_control(&sys::env::getpid()) {
        bail!(CmdError::NoJobControl("fg"));
    }
    let job = match fields.first() {
        None => spec::default_job(),
        Some(word) => {
            spec::parse_operand(word).ok_or(Report::new(CmdError::NoSuchJob("fg", word.clone())))?
        }
    };
    let rows = state.jobs.list()?;
    let index = state.jobs.select(&rows, &job, "fg")?;
    let row = rows.get(index).ok_or(Report::new(CmdError::Never))?;
    if !can_bring_forward(&row.state) {
        bail!(CmdError::JobTerminated("fg"));
    }
    bring_forward(&mut state, row, &rows, index)?;
    Ok(fields)
}

/// The run, in bash's measured order: the command line first, then `SIGCONT` for a job
/// that was stopped, then the terminal handed to the group the job owns — named by the
/// job's first process, which is the pid the row carries — and the stop-aware wait. The
/// terminal comes back before any report, the order `postlaunch/job_control.rs` measured.
fn bring_forward(
    state: &mut ShellState,
    row: &JobRow,
    rows: &[JobRow],
    index: usize,
) -> Result<(), Report<CmdError>> {
    emit(&command_line(row)?)?;
    let pidfd = state
        .jobs
        .pidfd_of(&row.name, row.pid)
        .ok_or(Report::new(CmdError::Never))?;
    // The hand-over first, then the resume: a job woken while the shell still holds the
    // terminal is stopped again the moment it touches it (`bg` measures exactly that), so
    // the terminal goes to the job's group before the `SIGCONT` — bash's order too. The
    // signal goes out whatever the listing says, because the listing's probe consumes the
    // stop it reports and a job the prompt already reported reads `Running`; a job that is
    // running simply ignores it. It goes to the whole group (a negative pid), because a
    // background job is a subshell plus the command it runs and the leader alone is not the
    // job.
    state.hand_over(&crate::job_control::job_group(&row.pid));
    let group = sys::Pid::from_raw(-row.pid.as_raw());
    sys::signal::kill(group, sys::signalfd::SIGCONT).change_context(CmdError::Task)?;
    let (status, times) = pidfd
        .wait_stop_or_exit_rusage()
        .change_context(CmdError::Task)?;
    state.reclaim();
    if matches!(status, WaitStatus::Stopped(_)) {
        emit(&report_line(row, spec::marker_at(rows.len(), index))?)?;
    } else {
        // XCU: `fg` removes the terminated job from the list known in the shell; a stop
        // stays listed, because bash's `jobs` still lists a stopped job (measured).
        forget::forget(row, state, &status, times)?;
    }
    state.record_status(status);
    Ok(())
}

/// The stop's report line, in the shape the listing renders — with the state word the wait
/// just answered, because the snapshot this run resolved was taken before the stop
/// (`state/jobs/list.rs`: the state is computed at list time, never a stored bit).
fn report_line(row: &JobRow, marker: &str) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out = row.head(marker)?;
    out.extend_from_slice(JobState::Stopped.word());
    out.push(b' ');
    out.extend_from_slice(row.cmd_bytes()?);
    out.push(b'\n');
    Ok(out)
}

/// The command line `fg` prints before it runs the job: the text the creation site stored,
/// verbatim, as one line.
fn command_line(row: &JobRow) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(row.cmd_bytes()?);
    out.push(b'\n');
    Ok(out)
}

/// A report line leaves through stdout, as every report of this family does (the `hash`
/// precedent: a failing write is a domain error the user can act on).
fn emit(bytes: &[u8]) -> Result<(), Report<CmdError>> {
    sys::OUT
        .write_all(bytes)
        .change_context(CmdError::JobControlWriteFailed)
}

mod forget;

#[cfg(test)]
mod tests;
