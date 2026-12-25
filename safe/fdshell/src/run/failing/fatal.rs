// mutants: -C --lib -C --test -C redirect -- -E 'test(/^run::failing::/) | binary(redirect)'

//! Fatal expansion failures (task #798): a `set -u` unbound read or a
//! `${v:?}` report ends a non-interactive run at the failing statement,
//! while the REPL absorbs the same `Err` and prompts again. The leaf is
//! read with `downcast_ref`, so a `change_context(CmdError::Resolve)` on
//! the way up does not bury it. LESSONS: "A nounset or `${v:?}` expansion
//! failure is fatal in script mode; the REPL absorbs the same error".

use core::error::Error;
use error_stack::Report;

use crate::error::cmd::CmdError;
use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

use super::fail;

/// The fatal leaf: an unbound read under `set -u` or a `:?`/`?` report.
/// Every other `ResolveError` leaf converts as before (task #771).
fn is_fatal_leaf<E: Error + Send + Sync + 'static>(report: &Report<E>) -> bool {
    matches!(
        report.downcast_ref::<ResolveError>(),
        Some(ResolveError::UnboundVariable { .. } | ResolveError::ParamNullOrNotSet { .. })
    )
}

/// Whether a report carries a fatal leaf under its frame (any frame type,
/// so the launch path's `LaunchError` report reads the same way).
pub(crate) fn is_fatal<E: Error + Send + Sync + 'static>(report: &Report<E>) -> bool {
    is_fatal_leaf(report)
}

/// Whether a raw `ResolveError` report is a fatal leaf (the forked child's
/// `substitute_args` boundary, before any re-contexting).
pub(crate) fn is_fatal_resolve(report: &Report<ResolveError>) -> bool {
    matches!(
        report.current_context(),
        ResolveError::UnboundVariable { .. } | ResolveError::ParamNullOrNotSet { .. }
    )
}

/// Whether a report is the already-reported `FatalExpansion` frame, whose
/// top level only exits (script mode) or prompts again (REPL) without
/// printing a second time.
pub(crate) fn is_fatal_expansion(report: &Report<CmdError>) -> bool {
    matches!(report.current_context(), CmdError::FatalExpansion)
}

/// Print the report once, set status 1, and return the silent
/// `FatalExpansion` frame (the child or the helper already printed it) —
/// the frame every caller propagates with `Err(...)`, since a fatal
/// landing never converts to `Ok`.
pub(crate) fn fatal(report: &Report<CmdError>, cell: &ForkCell<ShellState>) -> Report<CmdError> {
    match fail(report, cell) {
        Ok(()) => Report::new(CmdError::FatalExpansion),
        Err(report) => report,
    }
}

/// Land a `CmdError` result at an expansion boundary: a fatal leaf prints
/// once and ends the run; every other result rides through unchanged.
pub(crate) fn gate<T>(
    result: Result<T, Report<CmdError>>,
    cell: &ForkCell<ShellState>,
) -> Result<T, Report<CmdError>> {
    if let Err(ref report) = result
        && is_fatal(report)
    {
        return Err(fatal(report, cell));
    }
    result
}
