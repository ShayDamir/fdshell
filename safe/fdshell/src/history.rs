// mutants: -C --lib -C --test -C history -- -E 'test(/^history::/) | binary(history)'

//! The history list epic #198 asked for, measured against bash 5.3.9 on this host
//! (2026-11-25): the in-memory list of submitted lines, bounded by `HISTSIZE`, with the
//! `HISTCONTROL` policy in `policy`, the names' numbers in `vars`, and the `HISTFILE`
//! persistence in `file`.
//!
//! **The contract story #21 relies on** — this task owns the structure and #21 adds the
//! expansion reader: this is *the* list, no second copy; one entry per submitted logical
//! input, stored **verbatim**; a run whose stdin is not a terminal records nothing either
//! (measured: bash's non-interactive shell records and writes nothing), — as the REPL handed it over (trimmed, and unexpanded, so a
//! `!!` in a command is stored as the two characters that were typed and `histexpand`
//! stays out of this task); entries in submission order with index 0 the oldest, so the
//! newest recall slot is the last entry. A blank input is recorded in neither this list
//! nor the command counter (measured: bash records neither), and a multi-line command is
//! **one** entry — bash rewrites its newlines to `"; "` when it stores one, fdshell stores
//! them as typed (the divergence README owns). Ctrl+R incremental search is out of scope
//! (epic decision 4), and so are the `history` builtin and `fc` (task #649).
//!
//! The list has **one owner**: the `ShellState` field, and every reader reaches it through
//! this module. The editor gets a **snapshot** (data, not a borrow — the LESSONS recipe
//! that keeps its rows in-process), and the prompt's `\!` escape reads the length: the
//! split the measurement forced, since `\!` counts the list and `\#` counts the session's
//! command number, so the two diverge the moment the list is not empty
//! (`repl/prompt/value/shell.rs`, pinned there and by a pty row).

pub(crate) mod policy;
pub(crate) mod vars;

mod file;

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
    let Ok(line) = input.as_bytes() else {
        return;
    };
    let Ok(stored) = ShortCStr::from_vec(line.to_vec()) else {
        return;
    };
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

/// The startup read: the file's lines arrive in submission order, so they come first
/// (`file` owns the syscalls and the reading rules), and the count it put in is the
/// boundary the append path writes from.
pub(crate) fn load_at_startup(cell: &ForkCell<ShellState>) {
    let (path, bound) = {
        let Ok(state) = cell.borrow() else {
            return;
        };
        let Some(path) = vars::histfile(&state) else {
            return;
        };
        (path, vars::histsize(&state))
    };
    let list = file::read_lines(&path, &bound);
    let Ok(mut state) = cell.borrow_mut() else {
        return;
    };
    state.history = list;
    state.history_read = state.history.len();
    state.history_at_startup = true;
}

/// The exit write, called **after** the `EXIT` trap has run (measured: the trap's own
/// `cat $HISTFILE` sees the old file) on both paths that end the shell — the REPL's end of
/// input and the `exit` builtin. The borrow is released before the syscall (LESSONS).
pub(crate) fn write_at_exit(cell: &ForkCell<ShellState>) {
    let (path, append, payload) = {
        let Ok(state) = cell.borrow() else {
            return;
        };
        let Some(path) = vars::histfile(&state) else {
            return;
        };
        let append = state.options & crate::options::HISTAPPEND != 0;
        let lines = file::to_write(append, &state.history, state.history_read);
        if !file::should_write(append, state.history_at_startup, lines) {
            return;
        }
        (path, append, file::payload(&cap_of(&state), lines))
    };
    file::write(&path, append, &payload);
}

/// The cap the write runs under: `HISTFILESIZE` when that name answers anything, and —
/// measured — the `HISTSIZE` bound when it does not (`HISTSIZE=1` with a pre-populated
/// file left exactly one line).
fn cap_of(state: &ShellState) -> policy::Bound {
    match state.var_value(&ShortCStr::from(c"HISTFILESIZE")) {
        None => vars::histsize(state),
        Some(_) => vars::histfilesize(state),
    }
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
fn shift_boundary(read: usize, before: usize, after: usize) -> usize {
    read.saturating_sub(before.saturating_sub(after))
}

#[cfg(test)]
mod tests;
