// mutants: -C --lib -C --test -C umask -C --test -C last_arg -C --test -C arrays -C --test -C unset -C --test -C loops -C --test -C function_keyword -C --test -C cmd_subst -- -E 'test(/^tests::run::/) | test(/^tests::bracket::/) | binary(umask) | binary(last_arg) | binary(arrays) | binary(unset) | binary(loops) | binary(function_keyword) | binary(cmd_subst)'
use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

mod arith_cmd;
mod arms;
mod array_ops;
mod assign_array;
mod assign_str;
mod bracket_cmd;
mod loop_ctl;
mod scoped;
mod state;
mod umask;
mod unset;

/// Handle simple state-modifying parsed lines (assign, unset, umask, break, continue).
pub(crate) fn run_simple(
    parsed: &crate::parse::ParsedLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // The per-statement twin of `command_word::expand`'s scratch reset: an
    // assignment statement never reaches that pass, so the slot it reads must be
    // the one its **own** expansion filled — 0 when it performed none (task #533,
    // bash's `x=$(false); y=1; echo rc=$?` → `rc=0`). An argument substitution runs
    // in the child that launches the command, so only a parent-side one can leak.
    cell.borrow_mut()
        .change_context(CmdError::Never)?
        .last_substitution = None;

    if arith_cmd::run(parsed, cell)?
        || bracket_cmd::run(parsed, cell)?
        || array_ops::run(parsed, text, cell)?
    {
        return Ok(None);
    }
    if let Some(control) = loop_ctl::raise_statement(parsed, cell)? {
        return Ok(Some(control));
    }
    arms::dispatch(parsed, text, cell)
}
