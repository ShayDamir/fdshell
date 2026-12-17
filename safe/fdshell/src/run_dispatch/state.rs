//! The dispatch helpers that only change shell state: the `%fd` assignment, the
//! function definition, and the bookkeeping a bare assignment leaves behind. The
//! dispatcher in `run_dispatch.rs` keeps the routing.

// mutants: -C --lib -C --test -C umask -C --test -C last_arg -C --test -C arrays -C --test -C unset -C --test -C loops -C --test -C function_keyword -C --test -C cmd_subst -- -E 'test(/^tests::run::/) | binary(umask) | binary(last_arg) | binary(arrays) | binary(unset) | binary(loops) | binary(function_keyword) | binary(cmd_subst)'

use crate::error::cmd::CmdError;
use crate::parse::function_block::FunctionDef;
use crate::state::functions::StoredFunction;
use crate::state::{FdVar, ShellState};
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use sys::{ScriptText, Trace};

/// `%name=%value`: clone the source fd under the destination name, traced to the
/// source's origin, and leave the assignment's own state behind.
pub(super) fn assign_fd(
    var: &ShortCStr,
    value: &ShortCStr,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let src = state.fds.get(value).ok_or(CmdError::FdNotSet)?;
    let fd = src.fd.try_clone().change_context(CmdError::Fd)?;
    let trace = Trace::at(text.start, src.trace.origin.clone());
    state.set_fd_var(var.clone(), FdVar { fd, trace });
    state.clear_last_arg();
    state.set_last_exit(0);
    Ok(())
}

/// A function definition stores its body **and the redirections written on the
/// definition** under the definer's name; the run succeeded, so it leaves `$?` = 0.
/// The stored redirections are applied at every call, not here (POSIX #2.4, task
/// #180) — the definition itself runs as if it had none.
pub(super) fn function_def(
    def: &FunctionDef,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.functions.insert(
        def.name.clone(),
        StoredFunction {
            body: def.body.data.clone(),
            redirects: def.redirects.clone(),
        },
    );
    state.set_last_exit(0);
    Ok(())
}

/// The state a bare assignment statement leaves behind: `$_` cleared (as
/// bash does) and the exit status set to the last substitution the statement
/// performed — 0 when it performed none (POSIX #2.9.1, task #533) — or to 1 when
/// one of its writes was refused by a readonly name (task #732), which is the
/// status bash answers. The `$_` half is unchanged.
pub(super) fn finish_assignment(
    cell: &ForkCell<ShellState>,
    refused: bool,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let code = if refused {
        1
    } else {
        state
            .last_substitution
            .as_ref()
            .map_or(0, |s| s.exit_code())
    };
    state.clear_last_arg();
    state.set_last_exit(code);
    Ok(())
}
