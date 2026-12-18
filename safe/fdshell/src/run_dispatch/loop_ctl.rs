// mutants: -C --lib -C --test -C loops -C --test -C redirect_scope -C --test -C function_keyword -- -E 'test(/^run_dispatch::loop_ctl::/) | binary(loops) | binary(redirect_scope) | binary(function_keyword)'

//! Raising the in-process control statements (task #708). `break`, `continue`
//! and `return` are simple commands, so POSIX #2.4 gives their redirections to
//! the statement: each raise runs inside its own redirect scope, and the shell's
//! fds come back when the statement ends. The two failures land apart (task
//! #771): the open's failure is the statement's — all three are on `SPECIAL`, so
//! it converts in the default mode and aborts under `set -o posix` (task #631) —
//! and the raise's own failure is a runtime report that lands namelessly, the
//! shape bash continues on in both modes.

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::ParsedLine;
use crate::redirect::{RedirectDef, Scope};
use crate::run::failing;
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
            scoped(b"break", redirects, cell, || raise_break(count, cell))
        }
        ParsedLine::Continue { count, redirects } => {
            scoped(b"continue", redirects, cell, || raise_continue(count, cell))
        }
        ParsedLine::Return { code, redirects } => {
            scoped(b"return", redirects, cell, || raise_return(code, cell))
        }
        _ => Ok(None),
    }
}

/// The statement's two landings: the open's failure is special-gated (task
/// #631), the raise's failure is a nameless runtime report (task #771) — bash
/// continues on it in both modes, so it never rides the `SPECIAL` gate.
fn scoped(
    name: &[u8],
    redirects: &[RedirectDef],
    cell: &ForkCell<ShellState>,
    raise: impl FnOnce() -> Raised,
) -> Raised {
    let Some(scope) = failing::pass(name, Scope::open(redirects, cell), cell)? else {
        return Ok(None);
    };
    scope.run(|| match raise() {
        Ok(control) => Ok(control),
        Err(report) => failing::convert(report, cell).map(|()| None),
    })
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

/// `return`: legal only inside a function frame (bash: "can only `return' from
/// a function or sourced script" — the frame check is the raise's own bail);
/// the optional status becomes the function's own exit status.
fn raise_return(code: &Option<i32>, cell: &ForkCell<ShellState>) -> Raised {
    cell.borrow_mut()
        .change_context(CmdError::Never)
        .and_then(|mut state| {
            ensure!(state.in_frame(), CmdError::ReturnOutsideFunction);
            if let Some(n) = code {
                state.set_last_exit(*n);
            }
            Ok(LoopControl::Return)
        })
        .map(Some)
}
