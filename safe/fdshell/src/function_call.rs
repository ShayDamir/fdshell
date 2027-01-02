// mutants: --include-test fdshell --include-test last_arg --include-test function_keyword

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::BuiltinPrefix;
use crate::state::ShellState;
use crate::state::functions::StoredFunction;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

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
    let saved = positional::swap_positional(cell, &substituted, text)?;
    crate::state::frames::cell::push_frame(cell)?;
    let script = ScriptText::new(def.body.clone(), text.start, text.origin.clone());
    // The body runs in its own fd scope (task #46), popped before the
    // `local` frame on every path, so the call's fd bindings die at the
    // return like its `local` values do.
    let result = crate::state::fd_scopes::cell::scoped(cell, || {
        def_scope::run(&def.redirects, &script, cell)
    });
    // Restore the caller's positional parameters and the `local` frame before
    // propagating, so a body that fails (or `return`s out) leaks nothing.
    positional::restore_positional(cell, saved)?;
    crate::state::frames::cell::pop_frame(cell)?;
    // Bash applies the call's own `$_` after the body returns, on every exit
    // path (measured): the shared rule over the call's expanded arguments, the
    // call's command word when it consumed none. Inner updates stay visible
    // inside the body — the call is not an `eval`/`source` frame.
    {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_arg(crate::last_arg::last_word(&substituted, &cmdline.command));
    }
    Ok(settle::settle(result?))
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

mod def_scope;
mod positional;
mod settle;

#[cfg(test)]
mod tests;
