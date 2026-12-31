// mutants: --include-test fdshell --include-test jobs --include-test xtrace

//! `jobs` — the background jobs of the current shell execution environment
//! (task #675): **both** tables of `state.jobs`, the named one the `&>&name`
//! pidvar redirects fill and the nameless FIFO deque the plain `&` fills,
//! because POSIX `jobs` covers every background job started here and a plain `&`
//! is its canonical shape.
//!
//! One line per job, `[<job>] <cur> <state> <command>`, mirroring POSIX's
//! `[%d] %c %s %s`: the job slot is the task name for a named job and the pid
//! for a nameless one (the mapping README task #677 records), `<cur>` is `+` on
//! the most recent launch and `-` on the launch before it, and the command
//! column is the text the creation site stored, verbatim. `-p` prints only the
//! pid of every job, `-l` adds the process-group-id column, and
//! [`format`] holds that shape decision plus the rendering.
//!
//! The state is computed at list time by the zero-timeout pidfd poll of
//! `state/jobs/list.rs` — never a stored bit, so the states the epic has not
//! written yet are cheap — and a termination this run reports is **forgotten**:
//! POSIX removes the job's pid from the list, and the removal goes through
//! `task::reap_reported` so `wait` and the accumulated child times keep seeing
//! the same table. Consumption follows the format: the pid list reports nothing,
//! so it forgets nothing (measured against bash).
//!
//! Task #678 gave the listing its operand list, XCU's `jobs [-l] [job_id …]`: no
//! operands is the whole listing, operands are one row each **in argument order**,
//! resolved by `state/jobs/spec.rs` and printed with the marker the whole snapshot
//! gives them. The consumption rules are the flag shapes' own, unchanged.

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::state::jobs::list::{JobRow, JobState};
use crate::state::jobs::spec;
use crate::substitute::PercentArm;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

pub(crate) mod format;
mod help;

/// `jobs`: snapshot both tables, print one line per job — every row when no
/// operand named one, otherwise one row per operand in argument order — in the
/// shape the flags asked for, and forget the terminations the report formats
/// printed. rc 0 whatever it reaps (the POSIX no-operand-`wait` rule; bash
/// measures the same), and a word the resolver answers nothing for is the user's
/// error, which ends the run.
pub(crate) fn run_jobs(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin_traced(line, "jobs", cmdline, cell)?;
    // The operands are the job spec words, expanded before the resolver reads
    // them (task #632 R1); the `%` arm is **off** — `%name` here is a job spec, not
    // an fd variable (R2).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)?;
    if crate::help_scan::short(&fields, b"lnprs", b"", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(fields);
    }
    crate::xtrace::trace(b"jobs", &fields, cell);
    let (format, specs) = format::words::parse(&fields, "jobs")?;
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let rows = state.jobs.list()?;
    if specs.is_empty() {
        for index in 0..rows.len() {
            print_row(&format, &rows, index, &mut state)?;
        }
    } else {
        for spec in &specs {
            let index = state.jobs.select(&rows, spec, "jobs")?;
            print_row(&format, &rows, index, &mut state)?;
        }
    }
    state.set_last_exit(0);
    Ok(fields)
}

/// One row of the snapshot, rendered in the shape the flags asked for, with the
/// marker the whole snapshot gives it and the consumption that shape implies. The
/// resolver already answered with an index into this very snapshot.
fn print_row(
    format: &format::words::Format,
    rows: &[JobRow],
    index: usize,
    state: &mut ShellState,
) -> Result<(), Report<CmdError>> {
    let row = rows.get(index).ok_or(Report::new(CmdError::Never))?;
    match format {
        format::words::Format::Report { pgid_column } => {
            let marker = spec::marker_at(rows.len(), index);
            emit(&row.render(marker, *pgid_column)?)?;
            if row.state == JobState::Terminated {
                forget(row, state)?;
            }
        }
        format::words::Format::PidList => emit(&format::pid_line(row))?,
    }
    Ok(())
}

/// Every row leaves through the same write, with the error the user can act on
/// (the `hash` precedent).
fn emit(bytes: &[u8]) -> Result<(), Report<CmdError>> {
    sys::OUT
        .write_all(bytes)
        .change_context(CmdError::JobsWriteFailed)
}

/// A reported termination leaves the table through the removals `wait` uses (the
/// pids are unique, so the pid lookup finds the nameless table's entry), and the
/// task it hands back is reaped on the way out (LESSONS: "Report-then-forget
/// removal must reap").
fn forget(row: &JobRow, state: &mut ShellState) -> Result<(), Report<CmdError>> {
    let task = match &row.name {
        Some(name) => state.jobs.remove_named(name),
        None => state.jobs.remove_by_pid(row.pid),
    };
    if let Some(task) = task {
        crate::task::reap_reported(task, state).change_context(CmdError::Task)?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
