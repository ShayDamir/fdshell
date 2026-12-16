// mutants: -C --lib -C --test -C loops -C --test -C redirect_scope -C --test -C function_keyword -- -E 'test(/^run_dispatch::loop_ctl::/) | binary(loops) | binary(redirect_scope) | binary(function_keyword)'

//! Raising the in-process control statements (task #708). `break`, `continue`
//! and `return` are simple commands, so POSIX #2.4 gives their redirections to
//! the statement: each raise runs inside its own [`super::scoped`] scope, and the
//! shell's fds come back when the statement ends. The open's failure scope is the
//! caller's — all three are on [`crate::run::failing::SPECIAL`], so a failing open
//! aborts at the top level, which is `bash --posix`'s answer.

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::ParsedLine;
use crate::state::ShellState;
use error_stack::{Report, ResultExt, ensure};
use sys::fork_cell::ForkCell;

/// What raising a loop control leaves behind: the clamped signal, or the bail.
type Raised = Result<Option<LoopControl>, Report<CmdError>>;

/// The three control statements, each raised inside its redirect scope: one
/// pre-match helper, so `run_dispatch.rs` keeps its line budget and no arm can
/// forget the scope. Every other form falls through to `Ok(None)`.
pub(super) fn raise_statement(parsed: &ParsedLine, cell: &ForkCell<ShellState>) -> Raised {
    match parsed {
        ParsedLine::Break { count, redirects } => {
            super::scoped::run(redirects, cell, || raise_break(count, cell))
        }
        ParsedLine::Continue { count, redirects } => {
            super::scoped::run(redirects, cell, || raise_continue(count, cell))
        }
        ParsedLine::Return { code, redirects } => {
            super::scoped::run(redirects, cell, || raise_return(code, cell))
        }
        _ => Ok(None),
    }
}

/// Raise a `break`/`continue` at the loop depth this site has reached: `n` is
/// clamped to it (LESSONS "Clamp a `break`/`continue` count at the call site"),
/// depth 0 bails with `outside`, and the signal's own run succeeded, so it
/// leaves `$?` = 0 exactly as bash's `break`/`continue` builtins do (task #262).
/// `control` is `LoopControl::Break` or `Continue`.
fn raise(
    n: &u32,
    cell: &ForkCell<ShellState>,
    outside: CmdError,
    control: fn(u32) -> LoopControl,
) -> Raised {
    cell.borrow_mut()
        .change_context(CmdError::Never)
        .and_then(|mut state| {
            ensure!(state.loop_depth > 0, outside);
            state.set_last_exit(0);
            Ok(control(*n.min(&state.loop_depth)))
        })
        .map(Some)
}

/// `break`: the clamped signal, and the 0 its run leaves behind.
fn raise_break(n: &u32, cell: &ForkCell<ShellState>) -> Raised {
    raise(n, cell, CmdError::BreakOutsideLoop, LoopControl::Break)
}

/// `continue`: the clamped signal, and the 0 its run leaves behind.
fn raise_continue(n: &u32, cell: &ForkCell<ShellState>) -> Raised {
    raise(
        n,
        cell,
        CmdError::ContinueOutsideLoop,
        LoopControl::Continue,
    )
}

/// `return`: the optional status becomes the function's own exit status, and the
/// signal ends the call frame.
fn raise_return(code: &Option<i32>, cell: &ForkCell<ShellState>) -> Raised {
    if let Some(n) = code {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_exit(*n);
    }
    Ok(Some(LoopControl::Return))
}
