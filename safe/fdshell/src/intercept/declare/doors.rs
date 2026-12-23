// mutants: -C --lib -C --test -C declare -C --test -C local -- -E 'test(/^intercept::declare::/) | binary(declare) | binary(local)'

//! The pieces one operand is applied with (task #732, split by task #800 to keep
//! [`super::apply`] and [`super`] under the 90-LoC cap): the name rule both arms
//! share, and the scalar arm's two doors.
//!
//! The name is judged **after** expansion, as `export` judges it (task #166's
//! record), and the rejection names the **whole** word with its expanded value —
//! `declare %x=1` answers ``declare: `%x=1': not a valid identifier`` at rc 1
//! while every other operand still applies. `%` and `-` are **not** exempted
//! here (bash rejects `%x`); the option words never reach this code, because
//! [`crate::optparse`] has already parsed them.
//!
//! The order inside a declaration is **value first, mark second**: `declare -r
//! x=1` must succeed, and the gate would refuse its own mark otherwise.

use alloc::vec;
use sys::{ImportedStr, ShortCStr};

use crate::ident;
use crate::state::ShellState;

use super::specs::Surface;

/// The name rule both arms of [`super::apply`] share: the identifier rule on the
/// name **as expanded**, and bash's line — which names the **whole** word for a
/// scalar operand and the bare **name** for a region — when it refuses.
pub(super) fn accepts(
    state: &ShellState,
    surface: &Surface,
    name: &ShortCStr,
    word: &ShortCStr,
) -> bool {
    let bytes = name.as_bytes().unwrap_or(&[]);
    if ident::is_valid_identifier(bytes) {
        return true;
    }
    ident::print(&ident::diagnostic(
        &state.program_name.value,
        surface.label,
        word,
    ));
    false
}

/// The `NAME+=value` append form on these surfaces (task #776: `local` and
/// `export` adopt it, these do not): the identifier line, naming the whole
/// word with its `+`, as it did when the base still carried the suffix into
/// the name rule. Always a rejection.
pub(super) fn append_rejection(
    state: &ShellState,
    surface: &Surface,
    name: &ShortCStr,
    value: Option<&ImportedStr>,
) {
    ident::print(&ident::diagnostic(
        &state.program_name.value,
        surface.label,
        &crate::exports::named(name, value, true),
    ));
}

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
