// mutants: -C --lib -C --test -C history -- -E 'test(/^history::/) | binary(history)'

//! The history list epic #198 asked for, measured against bash 5.3.9 on this host
//! (2026-11-25): the in-memory list of submitted lines, bounded by `HISTSIZE`, with the
//! `HISTCONTROL` policy in `policy`, the names' numbers in `vars`, the `HISTFILE`
//! persistence rules in `file`, and its entry points in `persist`.
//!
//! **The contract story #21 relies on** — this task owns the structure and #21 added the
//! expansion step (`expand`), which the REPL runs before the record: this is *the* list, no
//! second copy; one entry per submitted logical input, stored **verbatim** as the REPL handed it
//! over (trimmed) — which since #21 means the **expanded** text, each designator replaced by the
//! entry it names (measured in bash's history file, 2026-11-30), while a heredoc body line stays
//! exactly as it was typed; a run whose stdin is not a terminal records nothing either
//! (measured: bash's non-interactive shell records and writes nothing); entries in submission
//! order with index 0 the oldest, so the
//! newest recall slot is the last entry. A blank input is recorded in neither this list
//! nor the command counter (measured: bash records neither), and a multi-line command is
//! **one** entry — bash rewrites its newlines to `"; "` when it stores one, fdshell stores
//! them as typed (the divergence README owns). Ctrl+R incremental search is out of scope
//! (epic decision 4). The commands that consume the list are task #649's: `history`
//! reads it through [`commands`] and `fc` edits it, and both leave the entry policy here.
//!
//! The list has **one owner**: the `ShellState` field, and every reader reaches it through
//! this module. The editor gets a **snapshot** (data, not a borrow — the LESSONS recipe
//! that keeps its rows in-process), and the prompt's `\!` escape reads the length: the
//! split the measurement forced, since `\!` counts the list and `\#` counts the session's
//! command number, so the two diverge the moment the list is not empty
//! (`repl/prompt/value/shell.rs`, pinned there and by a pty row).

pub(crate) mod expand;
pub(crate) mod policy;
pub(crate) mod vars;

pub(crate) mod commands;
pub(crate) mod file;
mod persist;

pub(crate) use expand::expand;
pub(crate) use persist::{load_at_startup, write_at_exit};

use alloc::vec::Vec;

use sys::ScriptText;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::history::policy::{record as policy_record, trim};
use crate::state::ShellState;

/// Record one submitted input, at the REPL's per-input point — the same site where the
/// command counter moves (`repl/run.rs`), so the two counters stay one site. The policy is
/// asked first, then the append, then the bound (`policy`). Infallible like `ps0::display`:
/// the whole feature is best-effort, in the silence the file measurements showed.
pub(crate) fn record(cell: &ForkCell<ShellState>, input: &ScriptText) {
    // The entry is the text's own `ShortCStr` (STYLE §6.3): cloning it is an
    // inline copy or an `Arc` bump, and a `ShortCStr` carries no NUL by type,
    // so the old `as_bytes`/`from_vec` bails were unreachable.
    let stored = input.data.clone();
    let Ok(mut state) = cell.borrow_mut() else {
        return;
    };
    let bound = vars::histsize(&state);
    if matches!(bound, policy::Bound::RecordsNone) || !state.interactive {
        return;
    }
    if !policy_record(&vars::control_of(&state), &state.history, &stored) {
        return;
    }
    let before = state.history.len() + 1;
    state.history.push(stored);
    trim(&bound, &mut state.history);
    state.history_read = shift_boundary(state.history_read, before, state.history.len());
}

/// The list as **data**: the snapshot the editor walks, which is what keeps it the pure
/// state machine #642 built (a `ShortCStr` clone is cheap by design, STYLE §6.3).
pub(crate) fn snapshot(cell: &ForkCell<ShellState>) -> Vec<ShortCStr> {
    let Ok(state) = cell.borrow() else {
        return Vec::new();
    };
    state.history.clone()
}

/// The `HISTSIZE` sync the setter calls (the only assignment with a sync of its own —
/// every other name is read live): measured, an assignment **trims the list that is
/// already there** (three commands, then `HISTSIZE=2`, left two lines in the file), so the
/// bound is not merely the rule for the next append.
pub(crate) fn sync_bound(state: &mut ShellState) {
    let bound = vars::histsize(state);
    let before = state.history.len();
    policy::trim(&bound, &mut state.history);
    state.history_read = shift_boundary(state.history_read, before, state.history.len());
}

/// The append boundary counts the entries the startup read put in that **survived** the bound,
/// so it moves only by what a trim dropped from the front — those were the read's, and the
/// entries behind them are this session's (`file::to_write` writes from here).
pub(crate) fn shift_boundary(read: usize, before: usize, after: usize) -> usize {
    read.saturating_sub(before.saturating_sub(after))
}

#[cfg(test)]
mod tests;
