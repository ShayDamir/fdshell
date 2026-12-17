// mutants: -C --lib -C --test -C declare -C --test -C local -- -E 'test(/^intercept::declare::/) | binary(declare) | binary(local)'

//! One operand's meaning: the name rule, the value write into the store the
//! letters choose, and the `-r` mark that follows it (task #732).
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

/// One operand, applied in order. The answer is whether it was rejected — bash
/// answers 1 for a call with a rejected operand and applies the rest.
pub(super) fn operand(
    surface: &Surface,
    letters: &[u8],
    name: &ShortCStr,
    value: Option<ImportedStr>,
    state: &mut ShellState,
) -> bool {
    let bytes = name.as_bytes().unwrap_or(&[]);
    if !ident::is_valid_identifier(bytes) {
        ident::print(&ident::diagnostic(
            &state.program_name.value,
            surface.label,
            &crate::exports::named(name, value.as_ref()),
        ));
        return true;
    }
    let rejected = match value {
        Some(value) => store(surface, letters, name, value, state),
        None => mark(surface, letters, name, state),
    };
    if letters.contains(&b'r') || surface.marks_readonly {
        state.mark_readonly(name);
    }
    rejected
}

/// The `NAME=value` form: the store the letters choose, and the surface's
/// violation line when the door refuses it. `-a` writes one element (bash's
/// `declare -a a=1` answers `declare -a a=([0]="1")`), `-x` the export table.
fn store(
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
fn mark(surface: &Surface, letters: &[u8], name: &ShortCStr, state: &mut ShellState) -> bool {
    if letters.contains(&b'a') && state.is_readonly(name) {
        surface.violation(state, name);
        return true;
    }
    if letters.contains(&b'x') {
        state.mark_exported(name);
    }
    false
}
