// mutants: -C --lib -C --test -C declare -C --test -C set_cmd -- -E 'test(/^intercept::declare::/) | binary(declare) | binary(set_cmd)'

//! The line one listed name renders (task #732): the two renderings differ and
//! both are measured — `declare -p` carries the `declare ` prefix and quotes a
//! scalar, the bare form carries neither, and the array shape is shared
//! ([`crate::state::render`]). The attribute letters come in bash's alphabetical
//! order and `--` is bash's "no attribute" spelling.

use alloc::vec::Vec;

use sys::ShortCStr;

use crate::state::ShellState;
use crate::state::render;

use super::list::Mode;

/// One name's line, `None` when no store holds it — the caller reports. A name
/// only the readonly set knows renders as its attributes and no value (bash's
/// `readonly a; declare -p a` answers `declare -r a`).
pub(super) fn line(state: &ShellState, mode: &Mode, name: &ShortCStr) -> Option<ShortCStr> {
    if !known(state, name) {
        return None;
    }
    let mut out = prefix(state, mode, name);
    out.push(name);
    if let Some(value) = value_of(state, mode, name) {
        out.push(c"=");
        out.push(&value);
    }
    Some(out)
}

/// A name any store holds: the string table, the array store, the export table
/// or the readonly set.
pub(super) fn known(state: &ShellState, name: &ShortCStr) -> bool {
    state.strings.contains_key(name)
        || state.str_arrays.contains_key(name)
        || state.exports.contains_key(name)
        || state.readonly.contains_key(name)
}

/// The name's value in the surface's own quoting: the store's array shape, or
/// the scalar quoted for the prefixed form and bare for the other.
fn value_of(state: &ShellState, mode: &Mode, name: &ShortCStr) -> Option<ShortCStr> {
    if let Some(array) = render::array(state, name) {
        return Some(array);
    }
    let scalar = state.strings.get(name)?;
    Some(if mode.prefixed {
        ShortCStr::concat(&[&c"\"".into(), &scalar.value, &c"\"".into()])
    } else {
        scalar.value.clone()
    })
}

/// `declare <attrs> ` for the prefixed form and nothing for the bare one.
fn prefix(state: &ShellState, mode: &Mode, name: &ShortCStr) -> ShortCStr {
    if !mode.prefixed {
        return ShortCStr::new();
    }
    let attrs = attributes(state, name);
    let mut out = ShortCStr::from(c"declare ");
    out.push(c"-");
    let dash: &[u8] = if attrs.is_empty() { b"-" } else { &attrs };
    out.push_checked(dash).ok();
    out.push(c" ");
    out
}

/// The attributes a name carries, in bash's order: the array store, the readonly
/// set and the export table.
pub(super) fn attributes(state: &ShellState, name: &ShortCStr) -> Vec<u8> {
    let mut attrs: Vec<u8> = Vec::new();
    if state.str_arrays.contains_key(name) {
        attrs.push(b'a');
    }
    if state.readonly.contains_key(name) {
        attrs.push(b'r');
    }
    if state.exports.contains_key(name) {
        attrs.push(b'x');
    }
    attrs
}
