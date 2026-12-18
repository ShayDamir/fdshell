// mutants: -C --lib -C --test -C arrays -C --test -C redirect -- -E 'test(/^tests::run::/) | binary(arrays) | binary(redirect)'

use crate::error::cmd::CmdError;
use crate::parse::ParsedLine;
use crate::run::failing;
use crate::state::{FdVar, ShellState};
use error_stack::{Report, ResultExt, bail};
use sys::fork_cell::ForkCell;
use sys::{ScriptText, ShortCStr, Trace};

/// Run an fd-array statement (indexed read-out, empty init, append). Returns
/// `true` when `parsed` was an array statement; `unset %arr[%src]` is an
/// `unset` target of its own (task #290), not an array statement.
///
/// The three forms carry the statement's redirections (POSIX #2.4, task #709):
/// the scope opens **before** the handler and the fds come back at the
/// statement's end — the statement-detector shape, because the `%` forms have no
/// measured row forcing the array-assignment arm's apply-first order. The open's
/// failure converts at the dispatch arm through `failing::pass`: a bare
/// assignment is not on `run/failing/special.rs::SPECIAL`.
pub(super) fn run(
    parsed: &ParsedLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    match parsed {
        ParsedLine::AssignFdIndex(var, value, index, redirects) => {
            let scope = super::scoped::run(redirects, cell, || {
                index_copy(var, value, *index, text, cell)
            });
            landing(scope, cell)
        }
        ParsedLine::AssignArrayEmpty(var, redirects) => {
            let scope = super::scoped::run(redirects, cell, || empty_array(var, cell));
            landing(scope, cell)
        }
        ParsedLine::AppendFd(var, value, redirects) => {
            let scope = super::scoped::run(redirects, cell, || append(var, value, text, cell));
            landing(scope, cell)
        }
        _ => Ok(false),
    }
}

/// One arm's landing: the open's failure converts (`failing::pass` prints the
/// report and sets status 1), and the statement ran either way.
fn landing(
    scope: Result<(), Report<CmdError>>,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    failing::pass(b"", scope, cell)?;
    Ok(true)
}

/// `%var=%arr[index]`: element `index` of the fd array `value`, cloned under
/// `var`.
fn index_copy(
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
    state.set_fd_var(var.clone(), FdVar { fd, trace });
    state.clear_last_arg();
    state.set_last_exit(0);
    Ok(())
}

/// `%var=[]`: an empty fd array under `var`.
fn empty_array(var: &ShortCStr, cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_empty_array(var.clone());
    state.clear_last_arg();
    state.set_last_exit(0);
    Ok(())
}

/// `%var+=%value`: append the fd `%value` to the fd array `var`.
fn append(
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
    state.append_array_entry(var, fd, value, trace);
    state.clear_last_arg();
    state.set_last_exit(0);
    Ok(())
}
