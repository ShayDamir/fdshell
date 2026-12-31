// mutants: --include-test fdshell --include-test loops

//! The `select` loop: the `for` loop's shape with a choice read in place of
//! the word list's next word. The redirections written after `done` open
//! **before** the word list is expanded (bash's order, measured), the menu
//! and the `PS3` prompt go to stderr, and each iteration reads one line
//! from stdin through the `read` putback machinery. An empty list runs
//! nothing at status 0; EOF ends the loop at status 1 with a bare `\n` on
//! stdout; a readonly refusal of `REPLY` or of the variable aborts the
//! loop at status 1 with no body (the `REPLY` refusal additionally prints
//! that `\n`). `break`/`continue` flow out as [`LoopControl`], as in `for`.

mod bind;
mod body;
mod choice;
mod menu;

use crate::error::cmd::CmdError;
use crate::loop_control::{LoopControl, in_loop};
use crate::parse::select_block::SelectBlock;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::Report;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

pub(crate) fn run_select(
    block: &SelectBlock,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // The redirections written after `done` belong to the whole loop: the
    // scope opens **before** the word list is expanded (bash's order,
    // measured), so a failing open leaves a `$(touch m)` word list
    // unexpanded, and it restores on every exit path (`Scope::run`).
    let scope = match crate::redirect::Scope::open(&block.redirects, cell) {
        Ok(scope) => scope,
        Err(report) => {
            failing::convert(report, cell)?;
            return Ok(None);
        }
    };
    scope.run(|| in_loop(cell, || body::run(block, text, cell)))
}

#[cfg(test)]
mod tests;
