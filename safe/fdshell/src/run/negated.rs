//! The `!` negation wrapper's run arm (POSIX #1.1, task #96): run the inner
//! statement through the ordinary dispatch, then invert its recorded status.
//! Only an `Ok` result inverts — `LoopControl` and `Err` propagate
//! untouched, so `! exit n` exits with `n` and a builtin `Err` aborts like
//! the unnegated form. The inner statement runs inside the errexit gate, so
//! a compound's own failure is exempt while it is inverted; the outer
//! `should_exit` check sees the inversion through
//! [`ShellState::status_negated`].

use alloc::boxed::Box;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::ParsedLine;
use crate::state::ShellState;

/// Run a `!`-negated statement. `negated` is the parity of the `!` run: an
/// even run runs the inner statement plainly and inverts nothing.
pub(super) fn run_negated(
    negated: bool,
    inner: &Option<Box<ParsedLine>>,
    inner_text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    let result = if negated {
        crate::cond::errexit::gated(cell, || run_inner(inner, inner_text, cell))?
    } else {
        run_inner(inner, inner_text, cell)?
    };
    if negated {
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .negate_last_status();
    }
    Ok(result)
}

/// The inner statement of a negation; a bare `!` has none and succeeds with
/// status 0, which the caller then inverts when negated.
fn run_inner(
    inner: &Option<Box<ParsedLine>>,
    inner_text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    match inner {
        Some(inner) => crate::run::run_parsed(inner, inner_text, cell, false),
        None => {
            cell.borrow_mut()
                .change_context(CmdError::Never)?
                .set_last_exit(0);
            Ok(None)
        }
    }
}
