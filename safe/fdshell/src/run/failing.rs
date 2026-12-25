// mutants: -C --lib -C --test -C redirect -- -E 'test(/^run::failing::/) | binary(redirect)'

//! The per-command landing of a failed command (task #179, POSIX XCU 2.5; the
//! family decision, task #771): the report is printed and the current command
//! fails with status 1 — not the errno — and the shell continues with the next
//! statement. Only the conversion sites live elsewhere (the simple-command
//! dispatch, the function-call frame, the block executors, the assignment arms
//! and `run_one`'s brace-guard path); this module owns the classification, the
//! POSIX gate and the conversion itself. The control-flow layers are untouched:
//! the conversion feeds the existing status channel and returns `Ok`, so the
//! gate, errexit and trap machinery run on it as they do on any status.

use core::fmt::Write;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::error::launch::LaunchError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

mod fatal;
mod special;
pub(crate) use fatal::{fatal as land_fatal, gate, is_fatal, is_fatal_expansion, is_fatal_resolve};
use special::is_special;

/// Classification: the abort channel's membership is the **parse layer's**
/// frame and the invariant's (`Never`) — every other frame is a runtime report
/// and converts, because bash's default mode continues on all of them (task
/// #771). LESSONS: "The abort channel's membership is a named frame list; the
/// posix gate is name-based, so the mode split is free". Producers
/// `change_context` the frame, so it is the current context at every conversion
/// site (`error_stack::Report` is not `Clone`, so the predicate stays
/// single-frame).
pub(crate) fn classifies(report: &Report<CmdError>) -> bool {
    !matches!(report.current_context(), CmdError::Parse | CmdError::Never)
}

/// The same for the launch path, whose report type is `LaunchError`; the match
/// runs before the simple-command path re-contexts it.
pub(crate) fn classifies_launch(report: &Report<LaunchError>) -> bool {
    matches!(report.current_context(), LaunchError::Redirect)
}

/// A special builtin keeps the abort scope **only in posix mode** (task #631):
/// bash's default mode converts its failing report like every other command,
/// and `set -o posix` restores the POSIX rule. The gate is name-based, so it
/// covers the whole runtime family task #771 widens here — every non-parse
/// frame, not only the redirect's. The borrow is dropped here — no caller
/// holds one across this call.
fn keeps_abort(name: &[u8], cell: &ForkCell<ShellState>) -> bool {
    is_special(name) && cell.borrow().is_ok_and(|state| state.posix())
}

/// The composition at the function-call frame and the intercepts: a
/// user-defined function (`is_function`) is not a special builtin, a
/// non-special intercepted command converts in both modes, and a special one
/// converts unless posix mode is on.
pub(crate) fn converts(
    name: &[u8],
    is_function: bool,
    report: &Report<CmdError>,
    cell: &ForkCell<ShellState>,
) -> bool {
    (is_function || !keeps_abort(name, cell)) && classifies(report)
}

/// The conversion: print the report the way the top level and the child path
/// do, and set the command's status to 1, so the caller continues with the
/// next statement.
pub(crate) fn fail<E>(
    report: &Report<E>,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let _ = writeln!(crate::io::Stderr, "{report:?}");
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(1);
    Ok(())
}

/// The boundary one-liner for the block executors, the assignment arms and
/// `run_one`'s brace-guard path: convert when the report classifies, propagate
/// it (the abort scope) when it does not.
pub(crate) fn convert(
    report: Report<CmdError>,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    if fatal::is_fatal(&report) {
        return fatal::fatal(&report, cell);
    }
    if !classifies(&report) {
        return Err(report);
    }
    fail(&report, cell)
}

/// The value-carrying landing: the assignment arms and the loop-control open
/// ride it. A name off `SPECIAL` (a bare assignment, task #631) converts in
/// both modes; a special one converts unless the posix bit is on. Anything on
/// the abort channel (`Parse`/`Never`) propagates unchanged.
pub(crate) fn pass<T>(
    name: &[u8],
    result: Result<T, Report<CmdError>>,
    cell: &ForkCell<ShellState>,
) -> Result<Option<T>, Report<CmdError>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(report) if fatal::is_fatal(&report) => {
            fatal::fatal(&report, cell)?;
            Ok(None)
        }
        Err(report) if !keeps_abort(name, cell) && classifies(&report) => {
            fail(&report, cell)?;
            Ok(None)
        }
        Err(report) => Err(report),
    }
}

/// The `run_dispatch.rs` `unset`/`umask` arm wrapper (task #631): both are on
/// `SPECIAL`, so their scope open converts in the default mode and propagates
/// under `set -o posix`. The scoped result itself is the handler's own status,
/// which the arm discards.
pub(crate) fn run_special<T>(
    name: &[u8],
    result: Result<T, Report<CmdError>>,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    pass(name, result, cell)?;
    Ok(())
}

#[cfg(test)]
mod tests;
