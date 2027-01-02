// mutants: --test-lib
//! Cell-level fd-scope push/pop (narrow borrows, the `frames::cell`
//! shape): the only part of `fd_scopes` that reaches the state through
//! the cell, and the single door every block runner uses.

use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::state::ShellState;

/// Enter an fd scope through the cell.
pub fn push_fd_scope(cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.begin_fd_scope();
    Ok(())
}

/// Leave the innermost fd scope through the cell, restoring the
/// first-touched bindings.
pub fn pop_fd_scope(cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.end_fd_scope();
    Ok(())
}

/// Run `run` inside one fd scope, popping it on every exit path: the
/// body's report propagates unchanged, the pop is best-effort on the
/// error path (the `run/group_exec` restore rule).
pub fn scoped<T>(
    cell: &ForkCell<ShellState>,
    run: impl FnOnce() -> Result<T, Report<CmdError>>,
) -> Result<T, Report<CmdError>> {
    push_fd_scope(cell)?;
    let result = run();
    match result {
        Ok(value) => {
            pop_fd_scope(cell)?;
            Ok(value)
        }
        Err(report) => {
            let _ = pop_fd_scope(cell);
            Err(report)
        }
    }
}
