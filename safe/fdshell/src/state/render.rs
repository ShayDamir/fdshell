// mutants: -C --lib -C --test -C declare -C --test -C set_cmd -- -E 'binary(declare) | binary(set_cmd)'

//! The **rendering** a listing prints for one stored name (task #732): the two
//! surfaces that show values agree on the array shape and differ only in the
//! prefix and in whether a scalar is quoted. `declare -p`/bare `declare`/`readonly`
//! print `NAME="value"` and `NAME=([0]="1" [1]="2")`; `set`'s listing prints
//! `NAME=value` and the **same** array shape with no prefix (measured, both).
//!
//! A name the store holds renders once, in array form, even when `strings` also
//! holds it: the scalar **is** index 0 (the one-namespace rule of
//! [`super::shell_arrays`]), so the listing must not print the scalar twice.

use alloc::collections::BTreeMap;
use sys::ImportedStr;
use sys::ShortCStr;

use super::ShellState;

/// The array shape both listings print for a name the store holds:
/// `([0]="1" [1]="2")`, and `()` when it holds no element. `None` is a name the
/// store does not hold — the scalar is each surface's own (bash measures
/// `a=(); set` printing `a=()` and `declare -p a` printing `declare -a a=()`).
pub(crate) fn array(state: &ShellState, name: &ShortCStr) -> Option<ShortCStr> {
    let store = state.str_arrays.get(name)?;
    Some(render(store))
}

fn render(store: &BTreeMap<usize, ImportedStr>) -> ShortCStr {
    let mut out = ShortCStr::new();
    out.push(c"(");
    let mut first = true;
    for (index, element) in store {
        if !first {
            out.push(c" ");
        }
        first = false;
        out.push(c"[");
        out.push(sys::format!("{index}").unwrap_or_default());
        out.push(c"]=");
        out.push(c"\"");
        out.push(&element.value);
        out.push(c"\"");
    }
    out.push(c")");
    out
}
