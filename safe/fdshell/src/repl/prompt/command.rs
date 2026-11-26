// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! `PROMPT_COMMAND` — the value bash ≥ 5.1 **executes** just before it draws the
//! primary prompt (task #653): the array's elements in index order, or the scalar as
//! the plain string, each run as a command list. `PS0` is the contrast this module is
//! always read against: bash *displays* that value and never runs it, so `$?` survives
//! it, while this one *is* a command — its own commands land in `$?` before `PS1` is
//! expanded, which is why the reference decorator's script opens with `_status=$?`.
//! bash puts both values back after the hook (measured 2026-11-26: a hook that changes
//! `$?` leaves the prompt's own `$?` alone); fdshell lets the hook keep what it
//! changed — the README's divergence, pinned by the row named in the tests below.
//!
//! Two gates are the drawer's own. The **interactive** gate is the prompt layer's
//! cached tty flag — bash runs the hook only in an interactive shell, and a `bash -c`
//! run answers silence — and it is read in a block so no borrow of the state is held
//! across the run (LESSONS: "Never hold a ForkCell borrow across a recursive call that
//! re-borrows"). The `promptvars` shopt does **not** gate the hook: the hook is
//! executed, not expanded, and only the `PS1` expansion is gated (measured: with the
//! shopt off the hook still runs, while `PS1` draws its stored text).
//!
//! The read is `elements_of`, so bash's one namespace answers both forms and the scalar
//! arrives at index 0 (task #422's bridge); an inherited environment value counts, as
//! bash measures. Unset answers no values, and an empty one — the whole value or a
//! single element — answers nothing to run (bash requires a *non-null* value; measured:
//! nothing runs and `$?` stays put), so no fork happens for it either.
//!
//! A failing element is reported and the shell keeps prompting — a prompt can never end
//! a session, the expansion stage's rule the hook inherits — and the next element still
//! runs. Nothing the hook *prints* joins the prompt record, so it is never counted in
//! its width (`width.rs`); a `$( … )` inside `PS1` is, because it lands in the record.

use alloc::vec::Vec;
use core::ffi::CStr;
use core::fmt::Write;
use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::error::cmd::CmdError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText, ShortCStr};

/// The name, as bash spells it. One read of it answers the scalar and the array
/// (task #422's one-namespace rule), so the two forms share this file.
const NAME: &CStr = c"PROMPT_COMMAND";

/// Run the hook before the primary prompt is drawn: every value [`pending`] answers,
/// each as a command list, in bash's order. The runner is `run_script` — the same one a
/// typed line uses, exactly bash's per-element `eval`, and the same shape for the scalar
/// ("as if it had been typed on the command line"). A loop-control signal raised inside a
/// hook is reported by the depth-0 clamp, because nothing at the prompt layer consumes
/// one; a report goes to stderr and the prompt keeps coming.
pub(crate) fn run(cell: &ForkCell<ShellState>) -> Result<(), Report<AppError>> {
    for value in pending(cell)? {
        let text = ScriptText::new(value, Position::new(1, 1), Origin::Shell);
        if let Err(report) = crate::script::run_script(&text, cell) {
            report_and_continue(report);
        }
    }
    Ok(())
}

/// The values to run, in bash's order: the store's elements in index order with the
/// scalar at index 0, and no values at all off a terminal (the cached flag, read in a
/// block so the run below never rides on a borrow). Empty values are dropped here — bash
/// requires a non-null value, so an empty one runs nothing (measured), and dropping it is
/// what keeps the no-fork promise. The values are owned and the borrow ends inside
/// (LESSONS: never hold a `Ref` across a syscall).
fn pending(cell: &ForkCell<ShellState>) -> Result<Vec<ShortCStr>, Report<AppError>> {
    let state = cell.borrow().change_context(AppError::Borrow)?;
    if !state.interactive {
        return Ok(Vec::new());
    }
    Ok(state
        .elements_of(&ShortCStr::from(NAME))
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect())
}

/// Report and continue: a failing element is reported and the shell carries on (bash
/// measured) — the `trap_exec::report_and_continue` precedent, one report per element.
fn report_and_continue(report: Report<CmdError>) {
    let _ = writeln!(crate::io::Stderr, "{report:?}");
}

#[cfg(test)]
mod tests;
