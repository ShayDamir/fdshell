// mutants: -C --lib -- -E 'test(/^tests::bracket::/)'

use crate::error::cmd::CmdError;
use crate::parse::ParsedLine;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

/// Run the `[[expr]]` conditional command: expand and evaluate `expr`
/// in-process and set the exit status to its truth value (bash: 0 when the
/// expression holds, 1 when it does not). Returns `true` when `parsed` was a
/// conditional command.
pub(super) fn run(
    parsed: &ParsedLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let ParsedLine::TestCommand(body) = parsed else {
        return Ok(false);
    };
    let bytes = body.as_bytes().change_context(CmdError::Never)?;
    let ok = crate::bracket::run(bytes, cell)?;
    // The `run` borrow of the cell ends here; `set_last_exit` reborrows.
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(i32::from(!ok));
    Ok(true)
}
