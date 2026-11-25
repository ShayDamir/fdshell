// mutants: -C --lib -C --test -C repl -C --test -C trap -C --test -C history -- -E 'binary(repl) | binary(trap) | binary(history)'

//! The end of the shell: the `EXIT` trap, then the history write.
//!
//! The order is measured (bash 5.3.9, this host, 2026-11-25): a trap whose action `cat`s
//! `HISTFILE` sees the **old** file, so the file is written after the trap has run — and it
//! is written once, here, at the end of the session, never per command (the same measurement
//! shows a mid-session `cat` of the file answering only what the startup read had put there).
//! The write is best-effort and silent, as bash is about every `HISTFILE` failure, so nothing
//! here reports anything.

use core::fmt::Write;

use crate::state::ShellState;
use crate::trap_exec;
use sys::fork_cell::ForkCell;

/// The end-of-input exit: the trap runs first, at most once per shell, and its report goes to
/// standard error as it did before (task #585's contract); then the history file is written
/// (`crate::history`).
pub(crate) fn finish(cell: &ForkCell<ShellState>) {
    if let Err(report) = trap_exec::run_exit_trap(cell) {
        let _ = writeln!(crate::io::Stderr, "{report:?}");
    }
    crate::history::write_at_exit(cell);
}
