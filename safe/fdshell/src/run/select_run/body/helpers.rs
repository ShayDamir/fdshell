// mutants: --include-test fdshell --include-test loops

//! The loop's small helpers: status writes and the body run under the
//! nesting cap.

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::select_block::SelectBlock;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

pub(super) fn set_status(cell: &ForkCell<ShellState>, code: i32) -> Result<(), Report<CmdError>> {
    cell.borrow_mut()
        .change_context(CmdError::Never)?
        .set_last_exit(code);
    Ok(())
}

/// Run the select body under the nesting cap; `Some` on break/continue/return.
pub(super) fn run_body(
    block: &SelectBlock,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // One fd scope per iteration (task #46), as in the other loops.
    crate::state::fd_scopes::cell::scoped(cell, || {
        crate::nest::deeper(cell, CmdError::NestingTooDeep, || {
            crate::repl::run_script(&block.body, cell)
        })
    })
}
