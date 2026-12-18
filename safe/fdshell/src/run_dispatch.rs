// mutants: -C --lib -C --test -C umask -C --test -C last_arg -C --test -C arrays -C --test -C unset -C --test -C loops -C --test -C function_keyword -C --test -C cmd_subst -- -E 'test(/^tests::run::/) | test(/^tests::bracket::/) | binary(umask) | binary(last_arg) | binary(arrays) | binary(unset) | binary(loops) | binary(function_keyword) | binary(cmd_subst)'
use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

mod arith_cmd;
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
    match parsed {
        crate::parse::ParsedLine::AssignFd(var, value, redirects) => {
            let opened = scoped::run(redirects, cell, || state::assign_fd(var, value, text, cell));
            let Some(()) = failing::pass(b"", opened, cell)? else {
                return Ok(None);
            };
        }
        crate::parse::ParsedLine::AssignStr(assign) => {
            let Some(refused) = failing::pass(b"", assign_str::set(assign, text, cell), cell)?
            else {
                return Ok(None);
            };
            state::finish_assignment(cell, refused)?;
        }
        crate::parse::ParsedLine::AssignStrs(assigns) => {
            let mut refused = false;
            for assign in assigns {
                let Some(no) = failing::pass(b"", assign_str::set(assign, text, cell), cell)?
                else {
                    return Ok(None);
                };
                refused |= no;
            }
            state::finish_assignment(cell, refused)?;
        }
        crate::parse::ParsedLine::AssignArray { assigns, redirects } => {
            let Some(()) =
                failing::pass(b"", assign_array::run(assigns, redirects, text, cell), cell)?
            else {
                return Ok(None);
            };
        }
        crate::parse::ParsedLine::Unset {
            options,
            targets,
            redirects,
        } => {
            let scope = scoped::run(redirects, cell, || unset::run(options, targets, cell));
            failing::run_special(b"unset", scope, cell)?;
        }
        crate::parse::ParsedLine::Umask {
            mode,
            dash_p,
            dash_s,
            redirects,
        } => {
            let scope = scoped::run(redirects, cell, || {
                umask::run(mode.as_ref(), *dash_p, *dash_s, cell)
            });
            failing::run_special(b"umask", scope, cell)?;
        }
        crate::parse::ParsedLine::Function(def) => state::function_def(def, cell)?,
        _ => {}
    }
    Ok(None)
}
