// mutants: --include-test fdshell --include-test arrays --include-test pipestatus

//! `PIPESTATUS`: the last pipeline's statuses, one per stage (task #652) — one of
//! the two values the reference decorator's init script saves **first**, precisely
//! because the hook's own commands would clobber them.
//!
//! This module owns the rules; the store's arms ([`super`]) ask it before their
//! normal lookup, so the braced arms, the `${#…[@]}` arm and the operator families
//! inherit the answer for free. Only what the store cannot answer is touched
//! elsewhere: the bare name (`substitute/resolve.rs`) and a single element
//! (`substitute/array_fields.rs`) — both of those lookups return a **borrow**, and a
//! rendered element has no home to borrow from (LESSONS: "Special parameters render
//! values, so the shared lookup returns owned `ShortCStr`s").
//!
//! Every rule is a bash 5.3.9 measurement on this box (2026-11-26; README owns the
//! user wording), in one list:
//!
//! * Regenerated after **every** command, a single command included — the array then
//!   holds one element, that command's status (`true` → `(0)`).
//! * One element per pipeline stage, in stage order, each rendered the way bash
//!   renders a status: the decimal exit code, a signal death as `128 + n` (bash
//!   reports `130` for `SIGINT`), no leading zeros.
//! * Writes land nowhere, **silently at rc 0**: the name is *not* bash-readonly
//!   (`readonly -p` does not list it), so no assignment, `+=(…)`, `[0]=…`, `declare`
//!   or `read` reports anything — the array is simply rebuilt after the command, and
//!   that is what makes the write unobservable. Running `readonly PIPESTATUS`
//!   explicitly *does* make a later assignment report `readonly variable` — that is
//!   the `readonly` builtin's rule, not this name's default state.
//! * `unset` takes nothing away: nothing is ever stored, so the name keeps answering.
//! * Not exported: `export PIPESTATUS` reports nothing and puts no row in a child
//!   environment (the `exports.rs` arm).
//! * `set -u` treats the name as always set and always an array, while an
//!   out-of-range index still bails, naming the whole `name[idx]`.
//! * `local` shadows the name in bash, and the `set`/`export -p` listings print it —
//!   both measured divergences (README), pinned rather than chased.

use alloc::vec::Vec;

use core::iter::once;

use sys::ShortCStr;
use sys::siginfo::WaitStatus;

use crate::state::ShellState;

/// The name, as bash spells it.
const NAME: &[u8] = b"PIPESTATUS";

/// Whether `name` is this special array's name. The store's reader arms ask it
/// before their normal lookup and its writer arms ask it before storing anything.
pub(crate) fn claims(name: &ShortCStr) -> bool {
    name.eq_bytes(NAME)
}

/// The array, rendered: [`ShellState::pipe_status_prefix`] — every stage but the
/// last — then [`ShellState::pipe_status_last`] when a `!` negated the last
/// status, else [`ShellState::last_status`], so `$?` stays the last element and
/// no status has two owners (the funnel in `state/setters.rs` is the one door
/// that fills both).
pub(crate) fn elements(state: &ShellState) -> Vec<ShortCStr> {
    state
        .pipe_status_prefix
        .iter()
        .map(render)
        .chain(once(render(
            state
                .pipe_status_last
                .as_ref()
                .unwrap_or(&state.last_status),
        )))
        .collect()
}

/// One status as bash renders it. A decimal number formats NUL-free, so the failure
/// [`sys::format!`] reports is not reachable here (the `winsize.rs::store` shape).
fn render(status: &WaitStatus) -> ShortCStr {
    sys::format!("{}", status.exit_code()).unwrap_or_default()
}

#[cfg(test)]
mod tests;
