//! The scope a definition's own redirections open **inside** every call (POSIX
//! #2.4, task #180): the list stored with the definition applies for the duration
//! of the call and is put back when the call ends. It sits **inside** the call's own
//! scope, so it applies last and wins over a redirection written on the call
//! (`f() { echo f; } > a; f > b` writes `a`, bash-measured), and restores first —
//! back to the call-time state, then the caller's scope (LESSONS "The redirect scope
//! restores in reverse apply order, on every exit path").
//!
//! An empty list opens no scope at all, so the per-command boundary of a call with
//! no definition redirect stays exactly as every existing pin measures it.
//!
//! The open's failure converts **here**, not at the caller's frame (task #631): a
//! definition's redirect belongs to the call, and a function is never a special
//! builtin, so it converts in both modes. The body's own report propagates
//! unchanged — a special builtin that aborts under `set -o posix` ends the run
//! through the call.
// mutants: -C --lib -C --test -C function_keyword -- -E 'test(/^function_call::/) | binary(function_keyword)'

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::redirect::RedirectDef;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::Report;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

/// Run the body with the definition's stored `redirects` applied for the duration
/// of the call. The scope opens **after** the caller has swapped the positional
/// parameters, so a definition target naming `"$1"` is the call's argument
/// (bash-measured). A failed open converts: the call fails with status 1 and its
/// body unrun, and the caller's frame is popped on the way out (LESSONS "A
/// function-call frame must be popped on **every** `try_call` exit path").
pub(crate) fn run(
    redirects: &[RedirectDef],
    body: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    if redirects.is_empty() {
        return run_body(body, cell);
    }
    let scope = match crate::redirect::Scope::open(redirects, cell) {
        Ok(scope) => scope,
        // No classification guard: `Scope::open` reports only the redirect layer
        // (its four `change_context(CmdError::Redirect)` sites), so there is no
        // other shape to propagate — an arm for it would be dead.
        Err(report) => {
            failing::fail(&report, cell)?;
            return Ok(None);
        }
    };
    scope.run(|| run_body(body, cell))
}

/// The body run itself, at the depth the call has already established.
fn run_body(
    body: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    crate::nest::deeper(cell, CmdError::NestingTooDeep, || {
        crate::script::run_script(body, cell)
    })
}
