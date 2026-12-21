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

use sys::{ImportedStr, ShortCStr};

use crate::ident;
use crate::state::{ShellState, readonly};

use super::{forms, specs::Surface};

/// One operand, applied in order. The answer is whether it was rejected — bash
/// answers 1 for a call with a rejected operand and applies the rest.
pub(super) fn operand(
    surface: &Surface,
    letters: &[u8],
    name: &ShortCStr,
    value: Option<ImportedStr>,
    state: &mut ShellState,
) -> bool {
    if !accepts(
        state,
        surface,
        name,
        &crate::exports::named(name, value.as_ref()),
    ) {
        return true;
    }
    let rejected = match value {
        Some(value) => forms::store(surface, letters, name, value, state),
        None => forms::mark(surface, letters, name, state),
    };
    if letters.contains(&b'r') || surface.marks_readonly {
        state.mark_readonly(name);
    }
    rejected
}

/// One `NAME=(…)` region (task #800). The store door is the **array** store with
/// or without `-a` — bash's region implies the array — the value lands first and
/// the marks second, as the scalar arm does, and the refusal line is the **bare**
/// one on every surface: the array door decides, not the surface (measured —
/// `declare -a x=(2)` over a readonly `x` answers ``sh: x: readonly variable``
/// where its scalar door answers the labelled one). The report names the **name**
/// alone, since bash has no row for the shape (it is a parse error there).
pub(super) fn array(
    surface: &Surface,
    letters: &[u8],
    name: &ShortCStr,
    elements: &[ImportedStr],
    state: &mut ShellState,
) -> bool {
    if !accepts(state, surface, name, name) {
        return true;
    }
    if !state.set_str_array(name, elements.to_vec()) {
        readonly::report(state, name);
        return true;
    }
    if letters.contains(&b'r') || surface.marks_readonly {
        state.mark_readonly(name);
    }
    if letters.contains(&b'x') {
        state.mark_exported(name);
    }
    false
}

/// The name rule both arms share: the identifier rule on the name **as expanded**
/// (task #166's record), and bash's line — which names the **whole** word for a
/// scalar operand and the bare **name** for a region — when it refuses.
fn accepts(state: &ShellState, surface: &Surface, name: &ShortCStr, word: &ShortCStr) -> bool {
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
