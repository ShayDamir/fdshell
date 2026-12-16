// mutants: -C --lib -C --test -C history -- -E 'test(/^history::vars::/) | binary(history)'

//! The names the history reads, and the numbers they answer: the layer that turns a
//! variable's text into a decision. Nothing here is seeded into the visible stores (no
//! default is written into the string table — seeding would move `set` output and its
//! pinned rows); every name is looked up on demand through `var_value`, which already
//! falls back to the inherited environment, so an assignment moves the rule for what
//! follows it — measured (task #644, bash 5.3.9 on this host, 2026-11-25).
//!
//! The two bounds differ in exactly one rule, and it is measured: an **unset** name
//! means the `HISTSIZE` default for `HISTSIZE` itself and **no cap** for
//! `HISTFILESIZE`. The grammar the numbers answer is the policy's (`policy::bound`,
//! `numarg`'s `LEGAL_NUMBER`), so a parseable number over zero bounds at the number, `0`
//! answers the name's own zero rule, and a parseable negative or an unparseable value —
//! `-1`, `abc`, `3abc`, `+4` — answers no bound.

use sys::ExportedCStr;
use sys::ShortCStr;

use crate::history::policy::{Bound, Control, bound, control};
use crate::state::ShellState;

/// bash's compiled `HISTSIZE` default, measured with both names unset on a pty: an
/// interactive bash kept exactly the last 500 of 701 commands.
pub(crate) const DEFAULT_HISTSIZE: usize = 500;

/// `HISTFILE`: the file's name, or `None` when the name is unset. An **empty** value is
/// no path either — measured, bash is silent about it and writes nothing (the same
/// silence as an unwritable path, which `file` owns).
pub(crate) fn histfile(state: &ShellState) -> Option<ExportedCStr> {
    let name = state.var_value(&ShortCStr::from(c"HISTFILE"))?;
    (!name.is_empty()).then(|| name.export())
}

/// `HISTSIZE`: unset answers the default above, `0` records nothing at all, and the rest
/// is the shared grammar.
pub(crate) fn histsize(state: &ShellState) -> Bound {
    bound(
        state.var_value(&ShortCStr::from(c"HISTSIZE")).as_ref(),
        Bound::Keep(DEFAULT_HISTSIZE),
        Bound::RecordsNone,
    )
}

/// `HISTFILESIZE`: the cap on the file's content — unset means no cap (unlike
/// `HISTSIZE`), and a `0` truncates the file to nothing, both measured.
pub(crate) fn histfilesize(state: &ShellState) -> Bound {
    let value = state.var_value(&ShortCStr::from(c"HISTFILESIZE"));
    match value {
        None => Bound::All,
        Some(_) => bound(value.as_ref(), Bound::All, Bound::Keep(0)),
    }
}

/// The `HISTCONTROL` table, read live (measured: an assignment mid-session moves the
/// policy for the commands that follow it).
pub(crate) fn control_of(state: &ShellState) -> Control {
    control(state.var_value(&ShortCStr::from(c"HISTCONTROL")).as_ref())
}

/// The number of entries a bound keeps, which is what the file's append boundary
/// (`ShellState::history_read`) needs: a bound that records nothing keeps no entries, so
/// nothing of a startup read survives it either.
pub(crate) fn keeps(bound: &Bound) -> usize {
    match bound {
        Bound::Keep(keep) => *keep,
        Bound::All => usize::MAX,
        Bound::RecordsNone => 0,
    }
}

#[cfg(test)]
mod tests;
