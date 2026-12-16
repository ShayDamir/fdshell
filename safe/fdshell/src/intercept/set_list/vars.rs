// mutants: -C --test -C set_cmd -- -E 'binary(set_cmd)'

//! Bare `set`: `$1..` (raw values) followed by `NAME=value` lines for all
//! string variables and exports, sorted by name. bash (measured 5.3.9) lists
//! only variables and functions, and no positional parameters at all —
//! fdshell's leading `$1..` is an accepted divergence (README).

use alloc::vec::Vec;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// `$1..` (raw values) followed by `NAME=value` lines for all string variables
/// and exports, sorted by name.
pub fn list_vars(cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let mut out = Vec::new();
    for p in &state.positional {
        out.extend_from_slice(p.value.as_bytes().change_context(CmdError::Resolve)?);
        out.push(b'\n');
    }
    let mut names: Vec<&ShortCStr> = state.strings.keys().collect();
    for name in state.exports.keys() {
        let bytes = name.as_bytes().change_context(CmdError::Resolve)?;
        if !names.iter().any(|n| n.eq_bytes(bytes)) {
            names.push(name);
        }
    }
    super::sort_by_bytes(&mut names);
    for name in names {
        let value = listed_value(&state, name)?;
        out.extend_from_slice(name.as_bytes().change_context(CmdError::Resolve)?);
        out.push(b'=');
        out.extend_from_slice(value.as_bytes().change_context(CmdError::Resolve)?);
        out.push(b'\n');
    }
    sys::OUT
        .write_all(&out)
        .change_context(CmdError::ListingWriteFailed("set"))?;
    state.set_last_exit(0);
    Ok(())
}

/// The value the listing shows for `name`: a name the parameter gate claims
/// answers its **recorded draw** when one exists — bash's `set` lists the drawn
/// value after a read and never draws here (measured, task #659) — and every
/// other name is the store row (the assigned bytes before the first read).
fn listed_value(state: &ShellState, name: &ShortCStr) -> Result<ShortCStr, CmdError> {
    if state.is_param_name(name)
        && let Some(drawn) = crate::random::recorded(state)
    {
        return Ok(drawn);
    }
    state
        .strings
        .get(name)
        .or_else(|| state.exports.get(name))
        .map(|row| row.value.clone())
        .ok_or(CmdError::Never)
}
