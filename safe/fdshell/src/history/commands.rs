// mutants: -C --lib -C --test -C history -- -E 'test(/^history::commands::/) | binary(history)'

//! The list's **mutators** (task #649): the removals and the push the `history` builtin
//! asks for, and the append-boundary bookkeeping each one owes. The entry policy is not
//! restated here — recording, the `HISTSIZE` bound and `HISTCONTROL` stay in
//! [`crate::history`] — so `-s` reaches the list through the same door the REPL uses, and
//! the file flags live in [`files`]. Every rule below is measured against bash 5.3.20 on
//! this host:
//!
//! * `-c` clears the list **and resets the session's append boundary to 0** (measured: with
//!   `histappend` on and a pre-existing file, only the entries typed after the clear were
//!   appended).
//! * `-d` leaves the boundary **alone**, clamped to the new length (measured both ways:
//!   deleting a startup entry keeps the session's set intact, deleting a session entry
//!   shrinks it by one).
//! * `-s` and `fc`'s pop leave it **alone** the same way, clamped (measured: an append after
//!   `history -s foo` carries the session's entries and never re-appends a startup one).

pub(crate) mod files;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::history;
use crate::state::ShellState;

/// The `HISTFILE` name as the explicit flags name it: the name's own text, or `None` when
/// the name is unset or empty (measured: bash answers `HISTFILE: parameter null or not set`
/// with rc 0, and is silent about an empty value).
pub(crate) fn histfile_name(cell: &ForkCell<ShellState>) -> Option<ShortCStr> {
    let Ok(state) = cell.borrow() else {
        return None;
    };
    let name = state.var_value(&ShortCStr::from(c"HISTFILE"))?;
    (!name.is_empty()).then(|| name.clone())
}

/// `history -c`: the list goes and the boundary resets, so the next append carries only
/// what comes after the clear.
pub(crate) fn clear(cell: &ForkCell<ShellState>) {
    let Ok(mut state) = cell.borrow_mut() else {
        return;
    };
    state.history.clear();
    state.history_read = 0;
}

/// `history -d N`: one entry out, the rest renumbered, the boundary clamped to the new
/// length and otherwise untouched. `false` is bash's out-of-range position.
pub(crate) fn delete(cell: &ForkCell<ShellState>, index: usize) -> bool {
    let Ok(mut state) = cell.borrow_mut() else {
        return false;
    };
    if index >= state.history.len() {
        return false;
    }
    state.history.remove(index);
    state.history_read = state.history_read.min(state.history.len());
    true
}

/// `history -s WORDS`: the command's own entry is dropped and the operands become **one**
/// entry, through the record policy and the bound (measured: `HISTCONTROL=ignorespace`
/// recorded nothing, and the boundary did not move). **No operands** leave the list alone:
/// bash keeps its own `history -s` entry and appends nothing (measured).
pub(crate) fn push(cell: &ForkCell<ShellState>, operands: &[ShortCStr]) {
    if operands.is_empty() {
        return;
    }
    pop_last(cell);
    let text = sys::ScriptText::new(join(operands), sys::Position::new(1, 1), sys::Origin::Stdin);
    history::record(cell, &text);
}

/// The command's own entry leaves the list and the boundary stays **where it was**, clamped
/// to the new length — the same rule `delete` follows (measured: `-s` and `fc` leave it
/// alone, so an append after them never re-appends a startup entry).
pub(crate) fn pop_last(cell: &ForkCell<ShellState>) {
    let len = history::snapshot(cell).len();
    if len > 0 {
        delete(cell, len - 1);
    }
}

/// The operands as one entry, joined with a single space (measured).
fn join(operands: &[ShortCStr]) -> ShortCStr {
    let mut out = ShortCStr::new();
    for (n, operand) in operands.iter().enumerate() {
        if n > 0 {
            out.push(c" ");
        }
        out.push(operand);
    }
    out
}

#[cfg(test)]
mod tests;
