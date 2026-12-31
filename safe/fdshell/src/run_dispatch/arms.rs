// mutants: --include-test fdshell --include-test umask --include-test last_arg --include-test arrays --include-test unset --include-test loops --include-test function_keyword --include-test cmd_subst

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::Report;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

use super::{assign_array, assign_str, scoped, state, umask, unset};

pub(super) fn dispatch(
    parsed: &crate::parse::ParsedLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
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
        crate::parse::ParsedLine::UmaskHelp { redirects } => {
            let scope = scoped::run(redirects, cell, || umask::help(cell));
            failing::run_special(b"umask", scope, cell)?;
        }
        crate::parse::ParsedLine::Function(def) => state::function_def(def, cell)?,
        _ => {}
    }
    Ok(None)
}
