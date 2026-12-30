use crate::error::cmd::CmdError;
use crate::state::ShellState;
use alloc::collections::VecDeque;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ScriptText, ShortCStr, Trace};

/// Replace `$1..` with the call's arguments, returning the saved parameters.
/// `$0` is not rebound (bash: a function call keeps the program name).
pub(super) fn swap_positional(
    cell: &ForkCell<ShellState>,
    args: &[ShortCStr],
    text: &ScriptText,
) -> Result<VecDeque<ImportedStr>, Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let saved = core::mem::take(&mut state.positional);
    let trace = Trace::at(text.start, text.origin.clone());
    let positional = args
        .iter()
        .map(|s| ImportedStr::new(s.clone(), trace.clone()))
        .collect();
    state.set_positional(positional);
    Ok(saved)
}

pub(super) fn restore_positional(
    cell: &ForkCell<ShellState>,
    saved: VecDeque<ImportedStr>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_positional(saved);
    Ok(())
}
