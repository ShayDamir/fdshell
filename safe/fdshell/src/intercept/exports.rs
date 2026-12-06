// mutants: -C --lib -C --test -C envvars -- -E 'binary(envvars)'

use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

pub(crate) fn run_export(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    super::validation::validate_intercept(line, "export", cmdline)?;

    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let rejected = crate::exports::handle_export(&cmdline.args, text, &mut state)
        .change_context(CmdError::ExportName)?;
    // bash answers 1 for a call whose operand it rejected, and 0 otherwise
    // (task #166); the script keeps running either way.
    state.set_last_exit(if rejected { 1 } else { 0 });
    Ok(true)
}
