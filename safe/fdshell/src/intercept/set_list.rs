//! `set`'s listing and named-option forms: bare `set` (variables), `set -F`
//! (fd variables), `set -o name`/`+o name` (one named option) and `set -o` (the
//! option list).

// mutants: -C --test -C set_cmd -C --test -C set_opts -- -E 'binary(set_cmd) | binary(set_opts)'

mod vars;

pub(super) use vars::list_vars;

use alloc::vec::Vec;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

pub(super) fn sort_by_bytes(names: &mut Vec<&ShortCStr>) {
    names.sort_by(|a, b| a.as_bytes().unwrap_or(&[]).cmp(b.as_bytes().unwrap_or(&[])));
}

/// All fd variables as `%name` lines, sorted by name.
pub(super) fn list_fds(cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let mut names: Vec<&ShortCStr> = state.fds.keys().chain(state.arrays.keys()).collect();
    sort_by_bytes(&mut names);
    names.dedup_by(|a, b| a.as_bytes().unwrap_or(&[]).eq(b.as_bytes().unwrap_or(&[])));
    let mut out = Vec::new();
    for name in names {
        out.push(b'%');
        out.extend_from_slice(name.as_bytes().change_context(CmdError::Resolve)?);
        out.push(b'\n');
    }
    sys::OUT
        .write_all(&out)
        .change_context(CmdError::ListingWriteFailed("set"))?;
    state.set_last_exit(0);
    Ok(())
}

/// `set -o name` enables, `set +o name` disables. An unknown name is the error
/// the short-flag parser reports for an unknown byte, on the same word.
pub(super) fn run_set_named(
    name: &ShortCStr,
    enable: bool,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let bit =
        crate::options::lookup(name).ok_or(CmdError::ShellOptionUnknown("set", name.clone()))?;
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.options = crate::options::set(state.options, bit, enable);
    state.set_last_exit(0);
    Ok(())
}

/// `set -o` with no name word: the option list as `name on`/`name off` lines.
pub(super) fn list_options(cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    sys::OUT
        .write_all(&crate::options::list(state.options))
        .change_context(CmdError::ListingWriteFailed("set"))?;
    state.set_last_exit(0);
    Ok(())
}
