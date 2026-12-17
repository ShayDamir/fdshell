// mutants: -C --lib -C --test -C declare -C --test -C strict -- -E 'test(/^state::/) | binary(declare) | binary(strict)'

//! The **readonly attribute** (task #732): the set of names `-r` marks, and the
//! violation line every write door prints when it refuses one.
//!
//! The attribute is a property of the **name**, global and never frame-scoped:
//! `readonly x=1` inside a function is global and outlives the call, and a
//! `local x=2` over a readonly name fails while the outer value stays visible
//! inside the call (measured, bash 5.3.20) — so [`ShellState::frames`] carries no
//! readonly entry, and `local -r` is out of this task's scope.
//!
//! The **gate** is the write doors, not this store: [`ShellState::set_var`] and
//! the three array writers refuse a marked name and answer `false`, and each
//! surface that reports prints **its own** wording and status (every row measured
//! on bash 5.3.20). The shapes below are the three bash prints; the writer is
//! `ident::print`, the name rule's own, so the `line N:` field stays dropped.

use alloc::vec;
use alloc::vec::Vec;

use core::ffi::CStr;

use sys::ShortCStr;

use super::ShellState;
use crate::ident;

impl ShellState {
    /// True when a write door must refuse `name`: the `-r` attribute outlives the
    /// call that set it, so the answer is the same inside and outside a function.
    pub(crate) fn is_readonly(&self, name: &ShortCStr) -> bool {
        self.readonly.contains_key(name)
    }

    /// Mark `name` readonly. The caller writes the value **first** and marks
    /// second, so `declare -r x=1` succeeds on a name that is not yet readonly.
    pub(crate) fn mark_readonly(&mut self, name: &ShortCStr) {
        self.readonly.insert(name.clone(), ());
    }
}

/// The bare violation, `<prog>: <name>: readonly variable\n` — the form of every
/// unlabelled write door (a plain assignment, `export`, `let`, `((…))`, `for`,
/// `read`, a prefix assignment, `getopts`' name write).
pub(crate) fn report(state: &ShellState, name: &ShortCStr) {
    ident::print(&line(state, &[], name, &readonly()));
}

/// The labelled violation, `<prog>: <label>: <name>: readonly variable\n` — the
/// form of `local`, `declare` and `typeset`.
pub(crate) fn report_labelled(state: &ShellState, label: &'static CStr, name: &ShortCStr) {
    let labels = [ShortCStr::from(label)];
    ident::print(&line(state, &labels, name, &readonly()));
}

/// `unset`'s own violation, `<prog>: unset: <name>: cannot unset: readonly
/// variable\n` — the one door whose tail is not `readonly variable`.
pub(crate) fn report_unset(state: &ShellState, name: &ShortCStr) {
    let labels = [c"unset".into()];
    ident::print(&line(state, &labels, name, &cannot_unset()));
}

/// `unset`'s door over one operand: the name it carries the attribute is
/// reported and **kept** (measured, task #732), and the answer is whether it was
/// refused — which is the statement's status, one per operand, the valid operands
/// still applying (bash's `unset x y` rule over `readonly x`).
pub(crate) fn refuses(state: &ShellState, name: &ShortCStr) -> bool {
    if !state.is_readonly(name) {
        return false;
    }
    report_unset(state, name);
    true
}

/// `<prog>[: <label>:]<name>: <tail>\n` — the shared shape of the three.
fn line(state: &ShellState, labels: &[ShortCStr], name: &ShortCStr, tail: &ShortCStr) -> ShortCStr {
    let colon: ShortCStr = c": ".into();
    let end: ShortCStr = c"\n".into();
    let mut parts: Vec<&ShortCStr> = vec![&state.program_name.value, &colon];
    for label in labels {
        parts.push(label);
        parts.push(&colon);
    }
    parts.push(name);
    parts.push(&colon);
    parts.push(tail);
    parts.push(&end);
    ShortCStr::concat(&parts)
}

fn readonly() -> ShortCStr {
    c"readonly variable".into()
}

fn cannot_unset() -> ShortCStr {
    c"cannot unset: readonly variable".into()
}
#[cfg(test)]
mod tests;
