// mutants: -C --lib -C --test -C job_control -- -E 'test(/^job_control::notify::/) | binary(job_control)'

//! The prompt boundary's job-status messages (task #679): POSIX's `set -m` says a
//! monitor-mode shell reports a job's status change **before the prompt**, and it
//! writes them to **stderr**; XCU 2.11 (Austin Group #1254) puts the completion report
//! on the same boundary. The prompt reader asks for the scan, one call at the top of its
//! loop, before the **primary** prompt is drawn.
//!
//! The rows come from the listing's own snapshot and the decision is the table below, so
//! this module holds no state of its own: the list-time probes **consume** the change they
//! report (the kernel reports each change once), so "the probe says `Stopped` now" is
//! exactly "this transition just happened and nobody has said it yet". A change somebody
//! else already consumed — the `^Z` report of `postlaunch/job_control.rs`, `fg`'s own
//! report, a `jobs` that listed it — is invisible here, and that is why a status change is
//! said **once**. A termination is told together with the removal and the reap the listing's
//! report-then-forget rule uses (LESSONS: "Report-then-forget removal must reap"); a stop is
//! told and its row stays, because bash's `jobs` still lists a stopped job (measured).
//!
//! A **continuation** has no row in the table: bash prints no `Continued` notification
//! (measured against bash 5.3.20 on this host, 2026-12-02), so nothing here says one. Where
//! the two shells part is the middle of a construct: bash reports the moment it notices, so
//! a change that lands while it sits at a `PS2` prompt is said there, while fdshell's
//! boundary is the primary prompt only — and a job whose death the shell has already waited
//! for (a `fg`ed job, whose pidfd poll stays readable) is not told at all, as bash measures.
//! The README's job-control section records both.

use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

use crate::app::AppError;
use crate::intercept::jobs_cmd::format;
use crate::state::ShellState;
use crate::state::jobs::list::{JobRow, JobState};
use crate::state::jobs::spec;
use crate::task;

use super::job_control;

/// What the boundary does with one row of the snapshot: say nothing, say it and keep the row,
/// or reap first and say it only if the reap **took** the child.
#[derive(Debug, PartialEq)]
enum Action {
    Silent,
    Say,
    SayIfReaped,
}

/// The decision table, one arm per state the list-time probes answer: a stop is said and
/// stays listed, a termination is said with its removal and reap, a live job is nothing to
/// report. Both report arms write the line in the listing's own shape, with the marker the
/// whole snapshot gives the row; a termination whose reap finds no child (the `fg` shape —
/// the shell already has that job's status) is not told, which is what bash measures.
fn action(state: &JobState) -> Action {
    match state {
        JobState::Stopped => Action::Say,
        JobState::Terminated => Action::SayIfReaped,
        JobState::Running => Action::Silent,
    }
}

/// The gate is the mode plus interactivity — the two conditions bash was measured on
/// (task #684's bit is the mode, the interactive seed seeds it on, and `set +m` turns it
/// back off) — plus the pid half the mode has always had: a forked `$(…)` subshell is not
/// the shell.
fn speaks(state: &ShellState, self_pid: &sys::Pid) -> bool {
    state.interactive && job_control(state, self_pid)
}

/// The scan, asked for at the top of the prompt reader's loop. Every row the table says
/// something about is written to **stderr** — the channel POSIX and bash give these messages,
/// while the `jobs` listing itself stays on stdout. A report that cannot be written is the
/// user's error, which the reader reports and carries on from.
pub(crate) fn before_prompt(cell: &ForkCell<ShellState>) -> Result<(), Report<AppError>> {
    let mut state = cell.borrow_mut().change_context(AppError::Borrow)?;
    if !speaks(&state, &sys::env::getpid()) {
        return Ok(());
    }
    let rows = state.jobs.list().change_context(AppError::Never)?;
    for (index, row) in rows.iter().enumerate() {
        // Only a termination is reaped: a stop is told and stays, and a live job is never
        // reaped — its reap would wait for a change that has not happened.
        let told = match action(&row.state) {
            Action::Silent => false,
            Action::Say => true,
            Action::SayIfReaped => reap(row, &mut state)?,
        };
        if told {
            say(row, spec::marker_at(rows.len(), index))?;
        }
    }
    Ok(())
}

/// One line, in the listing's own single-spaced, verbatim-command shape.
fn say(row: &JobRow, marker: &str) -> Result<(), Report<AppError>> {
    let line = format::render(row, marker, false).change_context(AppError::Never)?;
    sys::ERR
        .write_all(&line)
        .change_context(AppError::ReportWriteFailed)?;
    Ok(())
}

/// The removal and the reap a reported termination owes the tables (LESSONS:
/// "Report-then-forget removal must reap"), answering whether the child was **still the
/// shell's to reap**. The zero-timeout poll that named this row cannot tell a pending change
/// from one already taken, and a child `fg` has waited for leaves none: the reap answers
/// `ECHILD`, and bash says nothing for a death it has accounted for (measured) — so a reap
/// that does not reap says nothing here either. No other errno is reachable from the reap of
/// a row the poll called terminated (STYLE §4.10), so it is not carried on as an error.
fn reap(row: &JobRow, state: &mut ShellState) -> Result<bool, Report<AppError>> {
    let task = match &row.name {
        Some(name) => state.jobs.remove_named(name),
        None => state.jobs.remove_by_pid(row.pid),
    }
    .ok_or(Report::new(AppError::Never))?;
    Ok(task::reap_reported(task, state).is_ok())
}

#[cfg(test)]
mod tests;
