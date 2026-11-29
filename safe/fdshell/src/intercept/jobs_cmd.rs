// mutants: -C --lib -C --test -C jobs -- -E 'test(/^intercept::jobs_cmd::/) | binary(jobs)'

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
//! column is the text the creation site stored, verbatim.
//!
//! The state is computed at list time by the zero-timeout pidfd poll of
//! `state/jobs/list.rs` — never a stored bit, so the states the epic has not
//! written yet are cheap — and a termination this run reports is **forgotten**:
//! POSIX removes the job's pid from the list, and the removal goes through
//! `task::reap_reported` so `wait` and the accumulated child times keep seeing
//! the same table.

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::state::jobs::list::JobRow;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::fork_cell::ForkCell;

/// The two state words: the pidfd poll can see "exited", not the status, so one
/// word serves both (the epic's naming; bash's `Done`/`Exit n` split is #677's).
const RUNNING: &[u8] = b"Running";
/// The word for a job whose pidfd answered the zero-timeout poll as readable.
const TERMINATED: &[u8] = b"Terminated";

/// `jobs`: snapshot both tables, print one line per job, and forget the
/// terminations this run reported. rc 0 whatever it reaps (the POSIX
/// no-operand-`wait` rule; bash measures the same).
pub(crate) fn run_jobs(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin(line, "jobs", cmdline)?;
    // `-p` and `-l` are task #676, and job-spec operands are a non-goal of the
    // epic, so until #676 lands every argument is rejected.
    if !cmdline.args.is_empty() {
        bail!(CmdError::InvalidArgument { arg: "jobs" });
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let rows = state.jobs.list()?;
    for (index, row) in rows.iter().enumerate() {
        sys::OUT
            .write_all(&render(row, marker_at(rows.len(), index))?)
            .change_context(CmdError::JobsWriteFailed)?;
        if row.terminated {
            forget(row, &mut state)?;
        }
    }
    state.set_last_exit(0);
    Ok(true)
}

/// `+` on the most recent launch and `-` on the one before it, counted over the
/// whole snapshot before any removal (bash does the same: measured, three rows
/// kept their markers while two of them were reported-and-forgotten); every
/// older row gets the plain space.
fn marker_at(count: usize, index: usize) -> &'static str {
    match count - index {
        1 => "+",
        2 => "-",
        _ => " ",
    }
}

/// One rendered line, bytes all the way: the job slot is the name or the pid,
/// and the command column is the user's own text, which need not be UTF-8.
fn render(row: &JobRow, marker: &str) -> Result<Vec<u8>, Report<CmdError>> {
    let slot: Vec<u8> = match &row.name {
        Some(name) => name.as_bytes().change_context(CmdError::Never)?.to_vec(),
        None => alloc::format!("{}", row.pid).into_bytes(),
    };
    let cmd = row.cmd.as_bytes().change_context(CmdError::Never)?.to_vec();
    let word = if row.terminated { TERMINATED } else { RUNNING };
    let mut out: Vec<u8> = Vec::new();
    out.push(b'[');
    out.extend_from_slice(&slot);
    out.extend_from_slice(b"] ");
    out.extend_from_slice(marker.as_bytes());
    out.push(b' ');
    out.extend_from_slice(word);
    out.push(b' ');
    out.extend_from_slice(&cmd);
    out.push(b'\n');
    Ok(out)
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
