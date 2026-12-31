// mutants: --include-test fdshell --include-test xtrace

//! xtrace (`set -x` / `set +x`): print `<prefix><name> <args>` to stderr at each
//! dispatch entry, before the command runs.
//!
//! The prefix is the `PS4` variable, decoded and expanded **per use**: bash
//! re-expands it at every trace line, so `emit` asks `repl/prompt.rs`'s
//! `resolve_ps4` once per line (one fork per `$( … )`, as bash pays). The default
//! `+ ` is a read-time fallback — bash *seeds* `PS4` as a real variable, so an
//! unset one draws `+ ` here and a set-empty one draws nothing (measured). A
//! non-toggling `\[`…`\]` marker escape contributes nothing here: stderr is a raw
//! drawer. `${BASH_SOURCE}`, `${BASH_LINENO}` and `${BASH_COMMAND}` are ordinary
//! variables for fdshell — bash maintains their values per trace line, the
//! divergence the README records for task #621.
//!
//! Child dispatch prints substituted (expanded) arguments. Expanding
//! intercepts print the expanded field list, traced by the handler after its
//! expansion and before its body; raw words are printed only for `become`/
//! `exec`/`times`, the `cd %name` path, and pre-expansion bails (task #782).
//!
//! Security note: expanded values can carry secrets into stderr.

use alloc::vec::Vec;

use crate::options::XTRACE;
use crate::repl::prompt::resolve_ps4;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The measured bash default, kept as a read-time fallback: an unset `PS4` draws
/// it, a set-empty `PS4` draws nothing (which seeding the table would erase).
const DEFAULT_PS4: &[u8] = b"+ ";

/// xtrace a command from a `ForkCell` (the cell, never a borrow held here: the
/// prefix re-borrows it and can fork — see `emit`).
pub(crate) fn trace_cmd(
    name: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) {
    if traced(cell) {
        emit(name, &cmdline.args, cell);
    }
}

pub(crate) fn trace(name: &[u8], args: &[ShortCStr], cell: &ForkCell<ShellState>) {
    if traced(cell) {
        emit(name, args, cell);
    }
}

/// Trace a command regardless of the xtrace option — for `set -x`/`set +x`
/// themselves. Measured bash 5.3.20 prints **nothing** for `set -x` (xtrace is
/// off when the command runs) and prints `set +x`; fdshell prints both, the
/// accepted divergence `tests/xtrace.rs` pins (task #249).
pub(crate) fn trace_unconditional(name: &[u8], args: &[ShortCStr], cell: &ForkCell<ShellState>) {
    emit(name, args, cell);
}

/// The option, read through a borrow that ends here; a conflict draws no line,
/// which is what `trace_cmd`'s skipped borrow always did.
fn traced(cell: &ForkCell<ShellState>) -> bool {
    cell.borrow().is_ok_and(|state| state.option_on(XTRACE))
}

/// One trace line: the prefix resolved first — it re-borrows the cell and can
/// fork for a `$( … )` — then the write with no borrow held (LESSONS: never hold
/// a `Ref` across a syscall). A diagnostic path cannot fail, so a borrow conflict
/// or a resolve error falls back to the default prefix and stays silent; the
/// write's own error was already ignored. The whole line is assembled in memory
/// and written once, so forked pipeline stages do not interleave fragments on
/// the shared stderr.
fn emit(name: &[u8], args: &[ShortCStr], cell: &ForkCell<ShellState>) {
    let mut line = Vec::new();
    match resolve_ps4(cell, DEFAULT_PS4) {
        Ok(prefix) => line.extend_from_slice(&prefix),
        Err(_) => line.extend_from_slice(DEFAULT_PS4),
    }
    line.extend_from_slice(name);
    for arg in args {
        line.push(b' ');
        line.extend_from_slice(arg.as_bytes().unwrap_or(&[]));
    }
    line.push(b'\n');
    let _ = sys::ERR.write_all(&line);
}

#[cfg(test)]
mod tests;
