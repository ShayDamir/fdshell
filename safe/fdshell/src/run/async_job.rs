// mutants: --include-test fdshell --include-test async --include-test job_control --include-test set_opts
//! The plain `&` async job (task #326): fork the whole shell so the child
//! runs the statement through the **identical foreground path** (word-0
//! expansion, function lookup, parent-side intercepts, pipeline launch with
//! its internal reaping) inside its copy of `ShellState`, then exits — the one
//! difference is the standard's own (Austin Group #750, tasks #682 and #919): with job
//! control off the child installs the ignored `SIGINT`/`SIGQUIT` and a `/dev/null` stdin
//! (a bare pipeline's first stage keeps the shell's stdin) before it runs the list. The
//! parent records a nameless job and continues with status 0 —
//! bash's background shape, and the discarded child is what makes `cd x &` and
//! `exit &` leave the parent's state untouched.
//!
//! `spawn_list` is the cond-list's whole-list job (task #716): the same fork
//! and record shape (`record_job`, the one owner of the record), the child
//! re-enters `crate::cond::run_units` with every part foreground, and the
//! recorded `cmd` text is the whole list's — bash backgrounds the list, not
//! its last part.

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::ParsedLine;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::Report;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

mod child;

#[cfg(test)]
mod tests;

/// Run `parsed` asynchronously: fork the shell (`ForkCell::fork_pidfd`, the
/// single fork choke point), let the child run the foreground path and
/// `sys::exit` with its status, and record the child as a nameless job in the
/// parent (`$!` reports it, `wait`/`wait <pid>` reap it).
/// A `LoopControl` (`break`/`continue`/`exit` written in background)
/// terminates the child — it never reaches the parent.
pub(crate) fn spawn(
    parsed: &ParsedLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    child::fork_and_run(cell, text, &Spawn { parsed, text })
}

struct Spawn<'a> {
    parsed: &'a ParsedLine,
    text: &'a ScriptText,
}

impl child::ChildRun for Spawn<'_> {
    fn run(&self, cell: &ForkCell<ShellState>) -> ! {
        run_and_exit(self.parsed, self.text, cell)
    }
}

/// Run the cond list's whole text asynchronously (task #716): the plain `&`
/// makes the list **one** job, and the child re-enters [`crate::cond::run_units`]
/// with every part foreground. The record's command text is the whole list's —
/// bash shows the list where task #326 showed its last part.
pub(crate) fn spawn_list(
    text: &ScriptText,
    bodies: &[Vec<u8>],
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    child::fork_and_run(cell, text, &SpawnList { text, bodies })
}

struct SpawnList<'a> {
    text: &'a ScriptText,
    bodies: &'a [Vec<u8>],
}

impl child::ChildRun for SpawnList<'_> {
    fn run(&self, cell: &ForkCell<ShellState>) -> ! {
        run_list_and_exit(self.text, self.bodies, cell)
    }
}

/// The child side: the full foreground path, then `_exit` with its status.
#[allow(clippy::let_unit_value)] // `let _ =` isolates each call as its own gamma site
fn run_and_exit(parsed: &ParsedLine, text: &ScriptText, cell: &ForkCell<ShellState>) -> ! {
    // bash reseeds its subshells; this fork does too (task #651).
    let _ = crate::random::reseed_after_fork(cell);
    let _ = crate::job_control::apply_async_inheritance(cell, true);
    child::child_exit(cell, crate::run::run_parsed(parsed, text, cell, false))
}

/// The list child's side (task #716): the cond-list walk with every part
/// foreground — the same path the list took before the wrap — then `_exit` with
/// the child's last status.
#[allow(clippy::let_unit_value)] // `let _ =` isolates each call as its own gamma site
fn run_list_and_exit(text: &ScriptText, bodies: &[Vec<u8>], cell: &ForkCell<ShellState>) -> ! {
    // bash reseeds its subshells; this fork does too (task #651).
    let _ = crate::random::reseed_after_fork(cell);
    let single = text
        .as_bytes()
        .is_ok_and(|line| crate::cond::part_count(line) == 1);
    let _ = crate::job_control::apply_async_inheritance(cell, single);
    child::child_exit(cell, crate::cond::run_units(text, bodies, cell))
}
