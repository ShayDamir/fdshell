// mutants: --include-test fdshell --include-test arrays --include-test redirect

use crate::error::cmd::CmdError;
use crate::state::{FdVar, ShellState};
use error_stack::{Report, ResultExt, bail};
use sys::fork_cell::ForkCell;
use sys::{ScriptText, ShortCStr, Trace};

/// `%var=%arr[index]`: element `index` of the fd array `value`, cloned under
/// `var`.
pub(super) fn index_copy(
    var: &ShortCStr,
    value: &ShortCStr,
    index: usize,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let entry = match state.arrays.get(value) {
        Some(arr) => arr.get(index).ok_or(CmdError::ArrayIndexOutOfRange {
            name: value.clone(),
            index,
        })?,
        None if state.fds.contains_key(value) => {
            bail!(CmdError::NotAnArray {
                name: value.clone()
            })
        }
        None => bail!(CmdError::FdNotSet),
    };
    let fd = entry.fd.try_clone().change_context(CmdError::Fd)?;
    let trace = Trace::at(text.start, entry.trace.origin.clone());
    state.set_fd_var(var.clone(), FdVar { fd, trace })?;
    state.clear_last_arg();
    state.set_last_exit(0);
    Ok(())
}

/// `%var=[]`: an empty fd array under `var`.
pub(super) fn empty_array(
    var: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_empty_array(var.clone())?;
    state.clear_last_arg();
    state.set_last_exit(0);
    Ok(())
}

/// `%var+=%value`: append the fd `%value` to the fd array `var`.
pub(super) fn append(
    var: &ShortCStr,
    value: &ShortCStr,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    if state.arrays.get(var).is_none() && state.fds.contains_key(var) {
        bail!(CmdError::NotAnArray { name: var.clone() });
    }
    let src = state.fds.get(value).ok_or(CmdError::FdNotSet)?;
    let fd = src.fd.try_clone().change_context(CmdError::Fd)?;
    let trace = Trace::at(text.start, src.trace.origin.clone());
    state.append_array_entry(var, fd, value, trace)?;
    state.clear_last_arg();
    state.set_last_exit(0);
    Ok(())
}
