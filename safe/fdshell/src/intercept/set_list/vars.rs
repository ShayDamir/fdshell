// mutants: --include-test set_cmd

//! Bare `set`: `$1..` (raw values) followed by `NAME=value` lines for all
//! string variables, exports and **array** names, sorted by name. bash (measured
//! 5.3.9) lists only variables and functions, and no positional parameters at all
//! — fdshell's leading `$1..` is an accepted divergence (README).
//!
//! An array name renders `NAME=([0]="1" [1]="2")` with **no** `declare` prefix —
//! bash's two listings differ there (task #732): `declare -p` carries the prefix
//! and `set` does not, and both print the same element shape. A name the array
//! store holds renders once, in that form, because the scalar **is** index 0.

use alloc::vec::Vec;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::state::render;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// `$1..` (raw values) followed by `NAME=value` lines for all string variables,
/// exports and array names, sorted by name.
pub fn list_vars(cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    // #[gamma::skip(try.propagate_to_unwrap, reason = "no borrow is held when dispatch reaches list_vars, so borrow_mut() cannot answer Err here", tag = "unreachable")]
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let mut out = Vec::new();
    for p in &state.positional {
        // #[gamma::skip(try.propagate_to_unwrap, reason = "as_bytes fails only on corrupt length state, unreachable for API-built values", tag = "unreachable")]
        out.extend_from_slice(p.value.as_bytes().change_context(CmdError::Resolve)?);
        out.push(b'\n');
    }
    // An attribute-only export (`None`, task #768) has no value for `set` to
    // list — bash measures nothing for it — so only the valued rows join.
    let mut names: Vec<&ShortCStr> = state
        .strings
        .keys()
        .chain(
            state
                .exports
                .iter()
                .filter_map(|(n, v)| v.as_ref().map(|_| n)),
        )
        .chain(state.str_arrays.keys())
        .collect();
    super::sort_by_bytes(&mut names);
    names.dedup_by(|a, b| a.as_bytes().unwrap_or(&[]).eq(b.as_bytes().unwrap_or(&[])));
    for name in names {
        // #[gamma::skip(try.propagate_to_unwrap, reason = "every name in names comes from the strings, valued exports or str_arrays store, so listed_value always finds a row", tag = "unreachable")]
        let value = listed_value(&state, name)?;
        // #[gamma::skip(try.propagate_to_unwrap, reason = "as_bytes fails only on corrupt length state, unreachable for API-built values", tag = "unreachable")]
        out.extend_from_slice(name.as_bytes().change_context(CmdError::Resolve)?);
        out.push(b'=');
        // #[gamma::skip(try.propagate_to_unwrap, reason = "as_bytes fails only on corrupt length state, unreachable for API-built values", tag = "unreachable")]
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
/// other name is the store row (the assigned bytes before the first read). The
/// export fallback only ever sees a **valued** row: an attribute-only name is
/// kept out of the listing's name set (task #768).
fn listed_value(state: &ShellState, name: &ShortCStr) -> Result<ShortCStr, CmdError> {
    if let Some(array) = render::array(state, name) {
        return Ok(array);
    }
    if state.is_param_name(name)
        && let Some(drawn) = crate::random::recorded(state)
    {
        return Ok(drawn);
    }
    state
        .strings
        .get(name)
        .or_else(|| state.exports.get(name).and_then(Option::as_ref))
        .map(|row| row.value.clone())
        .ok_or(CmdError::Never)
}
