// mutants: -C --lib -C --test -C declare -C --test -C set_cmd -- -E 'test(/^intercept::declare::/) | binary(declare) | binary(set_cmd)'

//! The list and display forms (task #732): `declare -p NAME`, `declare -p`, the
//! bare `declare`, `readonly` and `typeset` with no operands.
//!
//! The two renderings differ and both are measured: `declare -p` carries the
//! `declare ` prefix and quotes a scalar, the bare form carries neither, and the
//! array shape is shared ([`crate::state::render`]). With no operands every
//! variable is listed — `strings ∪ exports ∪ str_arrays`, sorted — and the option
//! letters **filter** it (`-a` the arrays, `-x` the exports, `-r` the readonly
//! names); `readonly` forces `-r` whatever it was given.
//!
//! A named operand no store holds is reported (`declare: <name>: not found`) and
//! the call's status moves to 1; the other operands still render, in order.

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::ident;
use crate::state::ShellState;

use super::specs::Surface;

/// How the listing renders: the prefix and the letters that filter it.
pub(super) struct Mode {
    pub(super) prefixed: bool,
    pub(super) arrays: bool,
    pub(super) exports: bool,
    pub(super) readonly: bool,
}

impl Mode {
    /// The display form is the prefixed one whenever an attribute letter is given
    /// (`declare -a`/`-x`/`-r` all list `declare <attrs> NAME=value`, measured) and
    /// for `readonly`, which is prefixed whatever it is given and forces the
    /// readonly filter (`readonly` with no operands lists `declare -r NAME=…`).
    pub(super) fn of(surface: &Surface, letters: &[u8]) -> Mode {
        let attribute = letters.iter().any(|l| matches!(l, b'a' | b'r' | b'x'));
        Mode {
            prefixed: letters.contains(&b'p') || attribute || surface.name == "readonly",
            arrays: letters.contains(&b'a'),
            exports: letters.contains(&b'x'),
            readonly: letters.contains(&b'r') || surface.name == "readonly",
        }
    }
}

/// The listing the call prints. The answer is whether an operand was missing.
pub(super) fn list(
    surface: &Surface,
    letters: &[u8],
    names: &[ShortCStr],
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let state = cell.borrow().change_context(CmdError::Never)?;
    let mode = Mode::of(surface, letters);
    let mut out = Vec::new();
    let mut missing = false;
    for name in names {
        match super::display::line(&state, &mode, name) {
            Some(line) => out.push(line),
            None => {
                not_found(surface, &state, name);
                missing = true;
            }
        }
    }
    write(&out, "declare")?;
    Ok(missing)
}

/// Every name the letters keep, sorted: the merge [`set`]'s listing owns, plus
/// the array store, so an array name is listed once, in its array form.
pub(super) fn every_name(state: &ShellState, mode: &Mode) -> Vec<ShortCStr> {
    let mut names: Vec<ShortCStr> = state.strings.keys().cloned().collect();
    for name in state.exports.keys().chain(state.str_arrays.keys()) {
        if !names.iter().any(|held| same(held, name)) {
            names.push(name.clone());
        }
    }
    names.retain(|name| keeps(state, mode, name));
    sort(&mut names);
    names
}

/// The listing's own ordering: by bytes, the way [`set`]'s listing sorts.
fn sort(names: &mut [ShortCStr]) {
    names.sort_by(|a, b| a.as_bytes().unwrap_or(&[]).cmp(b.as_bytes().unwrap_or(&[])));
}

/// bash's line for an operand no store holds (measured: `declare -p nosuch`
/// answers `declare: nosuch: not found` at rc 1, and the other operands still
/// render). It is not the name rule's: the list form runs no identifier check.
fn not_found(surface: &Surface, state: &ShellState, name: &ShortCStr) {
    ident::print(&ShortCStr::concat(&[
        &state.program_name.value,
        &c": ".into(),
        &ShortCStr::from(surface.label),
        &c": ".into(),
        name,
        &c": not found\n".into(),
    ]));
}

fn same(a: &ShortCStr, b: &ShortCStr) -> bool {
    a.as_bytes().unwrap_or(&[]).eq(b.as_bytes().unwrap_or(&[]))
}

/// The letters' filter: `-a` the arrays, `-x` the exports, `-r` the readonly
/// names; no letter keeps every name.
pub(super) fn keeps(state: &ShellState, mode: &Mode, name: &ShortCStr) -> bool {
    (!mode.arrays || state.str_arrays.contains_key(name))
        && (!mode.exports || state.exports.contains_key(name))
        && (!mode.readonly || state.readonly.contains_key(name))
}

/// One line per name to stdout, best-effort: the listing's write failure is the
/// same `ListingWriteFailed` family `set`'s listing carries.
fn write(out: &[ShortCStr], surface: &'static str) -> Result<(), Report<CmdError>> {
    let mut buffer = Vec::new();
    for line in out {
        buffer.extend_from_slice(line.as_bytes().change_context(CmdError::Resolve)?);
        buffer.push(b'\n');
    }
    sys::OUT
        .write_all(&buffer)
        .change_context(CmdError::ListingWriteFailed(surface))?;
    Ok(())
}
