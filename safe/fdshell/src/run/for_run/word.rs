// mutants: --include-test fdshell --include-test loops --include-test trap

//! One word of the `for` list, and the body under it: extracted from
//! `for_run.rs` for the line budget (task #298 added the closer's
//! redirections there).

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::for_block::ForBlock;
use crate::state::{ShellState, readonly};
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

/// One word of the for list: for an fd for-var, an array reference in the
/// word list expands each entry as a dup; any other word binds as a string.
/// One word of the list, and the body under it. The answer is whether the loop's
/// binding of this word was refused by a readonly name (task #732), which is the
/// loop's own status. Each iteration runs in its own fd scope (task #46), so a
/// binding made for this word — or inside its body — dies with the iteration.
pub(super) fn run_for_word(
    forblock: &ForBlock,
    word: &sys::ImportedStr,
    cell: &ForkCell<ShellState>,
) -> Result<(Option<LoopControl>, bool), Report<CmdError>> {
    let dups = if forblock.var.starts_with(b"%") {
        super::array_word::dup_array_word(word, cell)?
    } else {
        None
    };
    match dups {
        Some(dups) => {
            let name = forblock
                .var
                .strip_prefix(b"%")
                .unwrap_or(forblock.var.clone());
            // One scope per dup entry, inside the loop: a binding the
            // body makes for one entry must not leak into the next.
            for fdvar in dups {
                let control = crate::state::fd_scopes::cell::scoped(cell, || {
                    cell.borrow_mut()
                        .change_context(CmdError::Never)?
                        .set_fd_var(name.clone(), fdvar)?;
                    run_body(forblock, cell)
                })?;
                if let Some(control) = control {
                    return Ok((Some(control), false));
                }
            }
            Ok((None, false))
        }
        None => {
            // The borrow ends here: the body re-borrows the cell.
            let stored = {
                let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
                let stored = state.set_var(forblock.var.clone(), word.clone());
                if !stored {
                    readonly::report(&state, &forblock.var);
                }
                stored
            };
            let control = crate::state::fd_scopes::cell::scoped(cell, || run_body(forblock, cell))?;
            Ok((control, !stored))
        }
    }
}

/// Run the for body under the nesting cap; `Some` on break/continue/return.
fn run_body(
    forblock: &ForBlock,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    crate::nest::deeper(cell, CmdError::NestingTooDeep, || {
        crate::repl::run_script(&forblock.body, cell)
    })
}
