// mutants: -C --lib -C --test -C wait -C --test -C pipestatus -- -E 'test(/^intercept::/) | test(/^task::/) | binary(wait) | binary(pipestatus)'
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

pub(crate) fn run_waitpid(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    super::validation::validate_intercept(line, "waitpid", cmdline)?;

    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let status = crate::task::try_wait(&cmdline.args, &mut state).change_context(CmdError::Task)?;
    state.record_status(status);
    Ok(true)
}
