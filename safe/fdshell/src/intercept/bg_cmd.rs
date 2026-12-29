// mutants: --include-test fdshell --include-test bg --include-test job_control --include-test xtrace

//! `bg` — put a job in the background (task #18): the shell resumes the job an operand
//! named, through the job's own pidfd (the table's handle), and says so in the report
//! shape this family already pins — the slot and the marker rules `jobs` renders by.
//!
//! The command belongs to the shell that has job control, i.e. the interactive one
//! (`job_control.rs`; `set -m` is task #684). Off job control bash answers `no job
//! control` at rc 1 (measured) and fdshell answers it at the same rc — `tests/bg.rs`.
//!
//! The operands are the shared resolver's (`state/jobs/spec.rs`), so fdshell's two own
//! handles, `&name` and a bare pid, are accepted where bash insists on the `%`. One
//! operand prints one report line, in argument order, and no operand is the default job —
//! measured to agree (`bg %1 %2` prints two lines). A job already in the background gets
//! a **report** at rc 0 (measured), not the rc-1 error family; a job this shell has
//! already reported as terminated is nothing to resume, and bash still lists it on the
//! same line it died on, answering `job has terminated` at rc 1 (measured) — only after
//! a prompt boundary, when the report has forgotten it, does the resolver's `no such job`
//! answer.

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::state::jobs::list::{JobRow, JobState};
use crate::state::jobs::spec::{self, Spec};
use crate::substitute::PercentArm;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// What `bg` can do with a job it resolved — the decision table, pinned in-process in
/// `bg_cmd/tests.rs`; every syscall below it stays thin.
#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    /// The job is stopped: `SIGCONT`, and the report line.
    Resume,
    /// The job is already in the background: a report, at rc 0 (measured).
    Already,
}

/// The action a job's state asks for. `None` is a termination: `bg` cannot put a
/// finished job in the background, and bash still lists it on the same line it died on
/// (measured: `job has terminated` at rc 1), so the gate raises `JobTerminated`; only
/// after a prompt boundary, when the report has forgotten it, does the resolver's
/// `no such job` answer.
pub(crate) fn action(state: &JobState) -> Option<Action> {
    match state {
        JobState::Stopped => Some(Action::Resume),
        JobState::Running => Some(Action::Already),
        JobState::Terminated => None,
    }
}

/// `bg [job_id]`: one report line per operand in argument order, or one for the default
/// job when no operand named one, and rc 0 whatever it resumes.
pub(crate) fn run_bg(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin_traced(line, "bg", cmdline, cell)?;
    // The job spec words expand before the resolver reads them (task #632 R1); the `%` arm is off —
    // `%name` here is a job spec, not an fd variable (R2).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)?;
    crate::xtrace::trace(b"bg", &fields, cell);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    if !state.job_control(&sys::env::getpid()) {
        bail!(CmdError::NoJobControl("bg"));
    }
    let rows = state.jobs.list()?;
    if cmdline.args.is_empty() {
        act(&mut state, &spec::default_job(), &rows)?;
    }
    for word in &fields {
        let job = spec::parse_operand(word)
            .ok_or(Report::new(CmdError::NoSuchJob("bg", word.clone())))?;
        act(&mut state, &job, &rows)?;
    }
    state.set_last_exit(0);
    Ok(fields)
}

/// One operand, resolved against the snapshot the whole listing reads, and the action its
/// state asks for. The marker is the whole snapshot's, as the listing pins it.
fn act(state: &mut ShellState, job: &Spec, rows: &[JobRow]) -> Result<(), Report<CmdError>> {
    let index = state.jobs.select(rows, job, "bg")?;
    let row = rows.get(index).ok_or(Report::new(CmdError::Never))?;
    match action(&row.state) {
        None => bail!(CmdError::JobTerminated("bg")),
        Some(Action::Already) => report(&already_line(job)?),
        Some(Action::Resume) => {
            resume(row)?;
            emit(&report_line(row, spec::marker_at(rows.len(), index))?)
        }
    }
}

/// The resume goes to the **group** the job owns — `SIGCONT` through `sys::signal::kill`,
/// the route the plan names, with the pid negated because a negative pid is a process group
/// (the group's leader is the job's first process, so the job's pid is its group's number).
/// The pidfd would reach only the leader, and a background job is a subshell plus the
/// command it runs: signalling the leader leaves the command stopped (measured against bash,
/// which resumes the whole job).
fn resume(row: &JobRow) -> Result<(), Report<CmdError>> {
    let group = sys::Pid::from_raw(-row.pid.as_raw());
    sys::signal::kill(group, sys::signalfd::SIGCONT).change_context(CmdError::Task)
}

/// The report line bash gives for a job it resumed: `[<slot>] <marker> <command> &`, in
/// fdshell's single-spaced, verbatim-command style, with the slot and marker rules the
/// listing pins (task #18's settled shape; epic #149's XCU padding details stay its own).
fn report_line(row: &JobRow, marker: &str) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out = row.head(marker)?;
    out.extend_from_slice(row.cmd_bytes()?);
    out.extend_from_slice(b" &\n");
    Ok(out)
}

/// The already-backgrounded report, on bash's channel and at its rc — a report, not the
/// rc-1 family. bash names the job by its job number; fdshell has none, so it names the
/// slot rule's own data: the word as typed, which is `&name`, a pid, or — for no operand
/// — the default job's word, `current`.
fn already_line(job: &Spec) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"bg: job ");
    out.extend_from_slice(job.word().as_bytes().change_context(CmdError::Never)?);
    out.extend_from_slice(b" already in background\n");
    Ok(out)
}

/// A report line leaves through stdout, as every report of this family does (the `hash`
/// precedent: a failing write is a domain error the user can act on).
fn emit(bytes: &[u8]) -> Result<(), Report<CmdError>> {
    sys::OUT
        .write_all(bytes)
        .change_context(CmdError::JobControlWriteFailed)
}

/// The report bash puts on stderr (measured: `2>/dev/null` swallows it).
fn report(bytes: &[u8]) -> Result<(), Report<CmdError>> {
    sys::ERR
        .write_all(bytes)
        .change_context(CmdError::JobControlWriteFailed)
}

#[cfg(test)]
mod tests;
