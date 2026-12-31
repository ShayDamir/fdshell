// mutants: --include-test fdshell --include-test loops

//! Binding the choice: `REPLY` first, then the `select` variable — bash's
//! `read_builtin` binds `REPLY` before `execute_select_command` binds the
//! variable, and a readonly refusal aborts the whole loop with no body.
//! The asymmetry is a consequence of that order: a `REPLY` refusal rides
//! the read's failure path and prints the EOF-style `\n` to stdout; a
//! variable refusal prints no newline. Each bind writes with `Origin::Stdin`
//! provenance, as `read`'s stdin writes do.

use crate::error::cmd::CmdError;
use crate::parse::select_block::SelectBlock;
use crate::state::{ShellState, readonly};
use error_stack::{Report, ResultExt};
use sys::ImportedStr;
use sys::ScriptText;
use sys::ShortCStr;
use sys::Trace;
use sys::fork_cell::ForkCell;

/// Bind `REPLY` to the raw line. `Ok(true)` when the write landed, `Ok(false)`
/// when a readonly `REPLY` refused it (reported, and the `\n` written by the
/// caller). A NUL byte in the line is the `read` site's error.
pub(super) fn bind_reply(
    data: &[u8],
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let value = ShortCStr::from_vec(data.to_vec()).change_context(CmdError::Read)?;
    let imported = ImportedStr::new(value, Trace::at(text.start, sys::Origin::Stdin));
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let stored = state.set_var(c"REPLY".into(), imported);
    if !stored {
        readonly::report(&state, &c"REPLY".into());
    }
    Ok(stored)
}

/// Bind the `select` variable to the selection. `Ok(true)` when the write
/// landed, `Ok(false)` when a readonly name refused it (reported).
pub(super) fn bind_var(
    block: &SelectBlock,
    selection: &[u8],
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let value = ShortCStr::from_vec(selection.to_vec()).change_context(CmdError::Read)?;
    let imported = ImportedStr::new(value, Trace::at(text.start, sys::Origin::Stdin));
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let stored = state.set_var(block.var.clone(), imported);
    if !stored {
        readonly::report(&state, &block.var);
    }
    Ok(stored)
}

#[cfg(test)]
mod tests;
