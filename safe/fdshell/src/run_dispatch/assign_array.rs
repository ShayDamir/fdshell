//! Running a `name=(w1 w2 …)` statement (task #422). Every element word goes
//! through the ordinary per-word pipeline — substitution, `IFS` splitting,
//! globbing — so bash's element semantics come free: `a=($(echo 1 2))` is two
//! elements, `a=("x y")` one, `a=("*")` one, `a=(*.nonexistent)` the literal
//! pattern. Indices are then sequential from 0, in the order written.
//!
//! The statement's redirections open **after** the application (task #612, bash
//! `A=(1) >d` → `[1] rc=1`): a failing open keeps the array and is converted to
//! status 1 by `failing::pass` at the dispatch arm, which stays unchanged. The
//! block executors open their scope first, on purpose — their body needs it.

// mutants: -C --lib -C --test -C arrays -C --test -C redirect -- -E 'binary(arrays) | binary(redirect)'

use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

use crate::array_operand::elements;
use crate::error::cmd::CmdError;
use crate::parse::ArrayAssign;
use crate::redirect::RedirectDef;
use crate::state::{ShellState, readonly};

/// Run the whole statement, then leave the state a bare assignment leaves it
/// (`$_` cleared, exit status zeroed — [`super::state::finish_assignment`]), then
/// open the statement's redirect scope and restore it at the statement's end
/// (POSIX #2.4).
pub(crate) fn run(
    assigns: &[ArrayAssign],
    redirects: &[RedirectDef],
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut refused = false;
    for assign in assigns {
        let elements = elements(assign, text, cell)?;
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        let stored = if assign.append {
            state.append_str_array(&assign.name, elements)
        } else {
            state.set_str_array(&assign.name, elements)
        };
        if !stored {
            readonly::report(&state, &assign.name);
            refused = true;
        }
    }
    super::state::finish_assignment(cell, refused)?;
    super::scoped::run(redirects, cell, || Ok(()))
}
