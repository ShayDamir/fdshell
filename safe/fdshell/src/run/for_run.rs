// mutants: -C --lib -C --test -C loops -C --test -C trap -- -E 'test(/^run::for_run::/) | binary(loops) | binary(trap)'

pub(crate) mod arith;
mod array_word;
mod word;

use crate::error::cmd::CmdError;
use crate::loop_control::{AtLevel, LoopControl, at_level, in_loop};
use crate::parse::for_block::ForBlock;
use crate::run::failing;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ImportedStr;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

pub(crate) fn run_for(
    forblock: &ForBlock,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // The redirections written after `done` belong to the whole loop (task
    // #298): the scope opens **before** the word list is expanded (bash's
    // order, measured), so a failing open leaves a `$(touch m)` word list
    // unexpanded, and it restores on every exit path (`Scope::run`). A failing
    // open fails the loop and the script continues (task #179).
    let scope = match crate::redirect::Scope::open(&forblock.redirects, cell) {
        Ok(scope) => scope,
        Err(report) => {
            failing::convert(report, cell)?;
            return Ok(None);
        }
    };
    scope.run(|| in_loop(cell, || run_for_body(forblock, text, cell)))
}

/// The loop's own status: 0 at its start, each iteration's body status while it
/// runs, and 1 at its end when a word the loop tried to bind was refused by a
/// readonly name (task #732 — bash measures rc 1 for `readonly x=1; for x in a`).
/// Every word binds the **same** name, so every word's answer is identical and
/// the last word's refusal *is* the loop's — an assignment, not a fold (rule 24:
/// no operator left at the site).
fn run_for_body(
    forblock: &ForBlock,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_exit(0);
    }
    // The word source is picked **once**, before the loop: a clause without `in`
    // takes the positional parameters (task #416), every other clause its own
    // words through the expansion pipeline.
    let words = if forblock.words_default_to_positional {
        positional_words(cell)?
    } else {
        failing::gate(
            crate::expand::expand_for_words(
                &forblock.words,
                &forblock.words_mask,
                &forblock.words_span,
                &forblock.words_quoted,
                text,
                cell,
            )
            .change_context(CmdError::Resolve),
            cell,
        )?
    };
    let mut refused = false;
    for word in &words {
        let (control, refused_word) = word::run_for_word(forblock, word, cell)?;
        refused = refused_word;
        // End-of-iteration boundary: pending traps run here, and one raised
        // inside an action wins over the body's own (the plan's merge rule).
        let control = crate::trap_exec::run_pending(cell)?.or(control);
        if let Some(control) = control {
            match at_level(control) {
                AtLevel::Stop => break,
                // The for list's next iteration is the next word.
                AtLevel::Next => {}
                AtLevel::Outer(rest) => return Ok(Some(rest)),
            }
        }
    }
    if refused {
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(1);
    }
    Ok(None)
}

/// The default list of a clause with no `in`: the positional parameters, read
/// the way `"$@"` reads them (task #416) — one word per parameter, verbatim (no
/// IFS split, no pathname expansion), nothing when none are set. The deque is
/// cloned **out** so no cell borrow is held across the body run (LESSONS:
/// "Never hold a ForkCell borrow across a recursive call that re-borrows").
fn positional_words(cell: &ForkCell<ShellState>) -> Result<Vec<ImportedStr>, Report<CmdError>> {
    let state = cell.borrow().change_context(CmdError::Never)?;
    Ok(state.positional.iter().cloned().collect())
}

#[cfg(test)]
mod tests;
