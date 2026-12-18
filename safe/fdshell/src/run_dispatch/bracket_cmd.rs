// mutants: -C --lib -- -E 'test(/^tests::bracket::/)'

use crate::error::cmd::CmdError;
use crate::parse::ParsedLine;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

/// Run the `[[expr]]` conditional command: expand and evaluate `expr`
/// in-process and set the exit status to its truth value (bash: 0 when the
/// expression holds, 1 when it does not). Returns `true` when `parsed` was a
/// conditional command. A failed evaluation is a nameless runtime report
/// (task #771): a conditional command is not special, so it converts — the
/// statement ran, status 1; the tokenize failure is a parse frame and stays
/// fatal.
pub(super) fn run(
    parsed: &ParsedLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let ParsedLine::TestCommand(body) = parsed else {
        return Ok(false);
    };
    let bytes = body.as_bytes().change_context(CmdError::Never)?;
    let ok = match failing::pass(b"", crate::bracket::run(bytes, cell), cell)? {
        Some(ok) => ok,
        None => return Ok(true),
    };
    // The `run` borrow of the cell ends here; `set_last_exit` reborrows.
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(i32::from(!ok));
    Ok(true)
}
