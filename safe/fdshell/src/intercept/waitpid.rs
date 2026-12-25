// mutants: -C --lib -C --test -C wait -C --test -C pipestatus -C --test -C xtrace -- -E 'test(/^intercept::/) | test(/^task::/) | binary(wait) | binary(pipestatus) | binary(xtrace)'
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::fork_cell::ForkCell;

pub(crate) fn run_waitpid(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "waitpid", cmdline, cell)?;
    // The key word expands before the lookup reads it (task #632 R1).
    let fields = super::expanded_words(cmdline, PercentArm::Fires, cell)?;
    crate::xtrace::trace(b"waitpid", &fields, cell);

    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let status = crate::task::try_wait(&fields, &mut state).change_context(CmdError::Task)?;
    state.record_status(status);
    Ok(fields)
}
