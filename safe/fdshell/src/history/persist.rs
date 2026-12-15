// mutants: -C --lib -C --test -C history -- -E 'test(/^history::/) | binary(history)'

//! The persistence entry points the REPL calls at its two ends: the startup read
//! and the exit write, and the cap the write runs under. The syscalls and the
//! measured rules are `file`'s, the names' numbers `vars`' and the bounds
//! `policy`'s; this is only the wiring — borrow the state, ask, release, write.

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::history::file;
use crate::history::policy;
use crate::history::vars;
use crate::state::ShellState;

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
    let _ = file::write(&path, append, &payload);
}

/// The cap the write runs under: `HISTFILESIZE` when that name answers anything, and —
/// measured — the `HISTSIZE` bound when it does not (`HISTSIZE=1` with a pre-populated
/// file left exactly one line).
pub(crate) fn cap_of(state: &ShellState) -> policy::Bound {
    match state.var_value(&ShortCStr::from(c"HISTFILESIZE")) {
        None => vars::histsize(state),
        Some(_) => vars::histfilesize(state),
    }
}
