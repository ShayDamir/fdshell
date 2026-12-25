// mutants: -C --lib -C --test -C last_arg -C --test -C function_keyword -- -E 'test(/^function_call::/) | binary(last_arg) | binary(function_keyword)'

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::BuiltinPrefix;
use crate::state::ShellState;
use crate::state::functions::StoredFunction;
use alloc::collections::VecDeque;
use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ScriptText, ShortCStr, Trace};

/// Run a user function call, executing the stored body in this shell. Arguments
/// replace `$1..` for the duration of the call (`$0` is not rebound). `look_up`
/// resolves the stored record once in the caller, which owns the command's own
/// redirect scope; the **definition's** redirections open inside the call, around
/// the body run ([`def_scope`], POSIX #2.4, task #180).
pub(crate) fn call(
    text: &ScriptText,
    cmdline: &crate::parse::CommandLine,
    def: &StoredFunction,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    let substituted = crate::run::failing::gate(
        crate::substitute::substitute_args(
            &cmdline.args,
            &cmdline.args_mask,
            &cmdline.args_span,
            &cmdline.args_quoted,
            cell,
        )
        .change_context(CmdError::Resolve),
        cell,
    )?;
    let saved = swap_positional(cell, &substituted, text)?;
    crate::state::frames::cell::push_frame(cell)?;
    let script = ScriptText::new(def.body.clone(), text.start, text.origin.clone());
    let result = def_scope::run(&def.redirects, &script, cell);
    // Restore the caller's positional parameters and the `local` frame before
    // propagating, so a body that fails (or `return`s out) leaks nothing.
    restore_positional(cell, saved)?;
    crate::state::frames::cell::pop_frame(cell)?;
    // Bash applies the call's own `$_` after the body returns, on every exit
    // path (measured): the shared rule over the call's expanded arguments, the
    // call's command word when it consumed none. Inner updates stay visible
    // inside the body — the call is not an `eval`/`source` frame.
    {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_arg(crate::last_arg::last_word(&substituted, &cmdline.command));
    }
    let mut control = result?;
    // The function body is the loop boundary (bash-measured): a `break`/`continue`
    // that escaped the body's own loops has no loop left to act on at the caller
    // level. Report the outside-loop condition the site check prints and drop the
    // signal, so the caller's loop keeps running; `$?` stays the 0 the raise left,
    // which is what bash's failed `break`/`continue` leaves too (task #262).
    control = match control {
        Some(LoopControl::Return) => None,
        Some(LoopControl::Break(_)) => {
            let report = Report::new(CmdError::BreakOutsideLoop);
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            None
        }
        Some(LoopControl::Continue(_)) => {
            let report = Report::new(CmdError::ContinueOutsideLoop);
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            None
        }
        other => other,
    };
    Ok(control)
}

/// The stored body of the function named by `cmdline`, or `None`. A
/// `builtin`/`command` prefix bypasses function lookup.
pub(crate) fn look_up(
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<StoredFunction>, Report<CmdError>> {
    if cmdline.prefix != BuiltinPrefix::None {
        return Ok(None);
    }
    let state = cell.borrow().change_context(CmdError::Never)?;
    Ok(state.functions.get(&cmdline.command).cloned())
}

/// Replace `$1..` with the call's arguments, returning the saved parameters.
/// `$0` is not rebound (bash: a function call keeps the program name).
fn swap_positional(
    cell: &ForkCell<ShellState>,
    args: &[ShortCStr],
    text: &ScriptText,
) -> Result<VecDeque<ImportedStr>, Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let saved = core::mem::take(&mut state.positional);
    let trace = Trace::at(text.start, text.origin.clone());
    let positional = args
        .iter()
        .map(|s| ImportedStr::new(s.clone(), trace.clone()))
        .collect();
    state.set_positional(positional);
    Ok(saved)
}

fn restore_positional(
    cell: &ForkCell<ShellState>,
    saved: VecDeque<ImportedStr>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_positional(saved);
    Ok(())
}

mod def_scope;

#[cfg(test)]
mod tests;
