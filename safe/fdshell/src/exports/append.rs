// mutants: -C --lib -C --test -C arrays -C --test -C local -C --test -C unset -C --test -C pipestatus -C --test -C envvars -- -E 'binary(arrays) | binary(local) | binary(unset) | binary(pipestatus) | binary(envvars)'
//! The `NAME+=value` append form on `export` (task #776), split out to
//! keep [`super`] under the 90-LoC cap.

use sys::{ImportedStr, ShortCStr};

use crate::state::{ShellState, readonly};

use super::scalar;

/// Fold the new value onto the name's current one — the array store's
/// element 0 when the name holds an array, the scalar (strings, then the
/// inherited environment) otherwise — and store through the same door the
/// plain form takes, so the readonly refusal and the export row are
/// reused, not duplicated.
pub(super) fn append_scalar(name: &ShortCStr, value: &ImportedStr, state: &mut ShellState) -> bool {
    let folded = ImportedStr::new(folded_value(name, value, state), value.trace.clone());
    if state.holds_str_array(name) {
        return append_array(name, folded, state);
    }
    scalar(name, Some(&folded), state)
}

/// The current value an append folds onto: element 0 (the scalar bridge
/// included) for an array-held name, else the scalar lookup.
fn folded_value(name: &ShortCStr, value: &ImportedStr, state: &ShellState) -> ShortCStr {
    let current = if state.holds_str_array(name) {
        state
            .elements_of(name)
            .into_iter()
            .next()
            .unwrap_or_default()
    } else {
        state.scalar_value(name).cloned().unwrap_or_default()
    };
    ShortCStr::concat(&[&current, &value.value])
}

/// An append to an array-held name: element 0, with the export attribute
/// as [`super::array`] takes it — an exported array ships no child row.
fn append_array(name: &ShortCStr, value: ImportedStr, state: &mut ShellState) -> bool {
    let stored = state.set_str_element(name, 0, value);
    state.mark_exported(name);
    if stored {
        return false;
    }
    readonly::report(state, name);
    true
}
