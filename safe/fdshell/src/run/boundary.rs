// mutants: -C --lib -C --test -C trap -- -E 'test(/^tests::run::/) | binary(trap)'

//! The trap boundary of a completed statement: [`super::run_parsed`]'s two
//! result-carrying arms run their pending traps here before propagating.

use error_stack::Report;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::state::ShellState;

/// Run pending traps at the boundary of a completed simple command or
/// pipeline, then propagate the command's own result. The action runs
/// **before** a failing command's report is printed (bash measured, task
/// #585: a signal landing during a blocking `read` shows the action, then the
/// report — the plan's pin), and control flows merge with the action's
/// `break`/`continue` winning over the command's own (the plan's rule).
pub(super) fn run_at_boundary(
    result: Result<Option<LoopControl>, Report<CmdError>>,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    match result {
        Ok(control) => crate::trap_exec::run_pending(cell).map(|raised| raised.or(control)),
        Err(report) => {
            crate::trap_exec::run_pending(cell)?;
            Err(report)
        }
    }
}
