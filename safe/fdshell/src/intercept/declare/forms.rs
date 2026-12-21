// mutants: -C --lib -C --test -C declare -C --test -C local -- -E 'test(/^intercept::declare::/) | binary(declare) | binary(local)'

//! The scalar operand's two forms (task #732, split by task #800 to keep
//! [`super::apply`] under the 90-LoC cap): the `NAME=value` write into the store
//! the letters choose, and the bare `NAME` mark.
//!
//! Both answer "this operand was refused", which is the call's status, and both
//! report through [`Surface::violation`] — the labelled line for `declare` and
//! `typeset`, the bare one for `readonly` (the surface decides for the **scalar**
//! door; the array door's wording is [`super::apply::array`]'s own).

use alloc::vec;
use sys::{ImportedStr, ShortCStr};

use crate::state::ShellState;

use super::specs::Surface;

/// The `NAME=value` form: the store the letters choose, and the surface's
/// violation line when the door refuses it. `-a` writes one element (bash's
/// `declare -a a=1` answers `declare -a a=([0]="1")`), `-x` the export table.
pub(super) fn store(
    surface: &Surface,
    letters: &[u8],
    name: &ShortCStr,
    value: ImportedStr,
    state: &mut ShellState,
) -> bool {
    let stored = if letters.contains(&b'a') {
        state.set_str_array(name, vec![value])
    } else if letters.contains(&b'x') {
        state.set_export(name.clone(), value)
    } else {
        state.set_var(name.clone(), value)
    };
    if stored {
        return false;
    }
    surface.violation(state, name);
    true
}

/// The bare `NAME` form. Only `-a` reports against a readonly name (measured:
/// `readonly x=1; declare -a x` answers `declare: x: readonly variable`, while
/// `declare x`, `declare -x x` and `declare -r x` all answer rc 0).
pub(super) fn mark(
    surface: &Surface,
    letters: &[u8],
    name: &ShortCStr,
    state: &mut ShellState,
) -> bool {
    if letters.contains(&b'a') && state.is_readonly(name) {
        surface.violation(state, name);
        return true;
    }
    if letters.contains(&b'x') {
        state.mark_exported(name);
    }
    false
}
