//! The owned twin of [`super::fields::with_fields`]: for a caller that
//! already owns its `CommandLine` (task #268's `timeout` target), the
//! rebuild moves the line's fields instead of cloning them.

// mutants: -C --lib -C --test -C cmd_subst -- -E 'test(/^command_word::/) | binary(cmd_subst)'

use alloc::vec;
use alloc::vec::Vec;
use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::mask::MaskBit;
use crate::parse::CommandLine;
use crate::state::ShellState;

use super::args::{LeadingArgs, consume, push_quoted};
use super::fields::next_command;

/// [`super::args::leading_args`]'s owned twin: the unconsumed remainder of
/// the argument quartet is `split_off` the `CommandLine` the caller already
/// owns, and the line's other fields ride back in it for the caller to move
/// out — no quartet or `env_assigns`/`captures`/`redirects` clone.
fn leading_args_owned<I: Iterator<Item = ShortCStr>>(
    fields: I,
    mut cmdline: CommandLine,
    consumed: usize,
) -> Result<(LeadingArgs, CommandLine), Report<CmdError>> {
    let mut quartet: LeadingArgs = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    push_quoted(fields, &mut quartet)?;
    quartet.0.extend(split_rest(&mut cmdline.args, consumed));
    quartet
        .1
        .extend(split_rest(&mut cmdline.args_mask, consumed));
    quartet
        .2
        .extend(split_rest(&mut cmdline.args_span, consumed));
    quartet
        .3
        .extend(split_rest(&mut cmdline.args_quoted, consumed));
    Ok((quartet, cmdline))
}

/// The entries at or past `consumed`, removed from `v` (clamped to the
/// list's end, so a consumed count that ran the list out yields empty).
fn split_rest<T>(v: &mut Vec<T>, consumed: usize) -> Vec<T> {
    v.split_off(consumed.min(v.len()))
}

/// Rebuild an owned command line from word 0's field list, moving
/// `env_assigns`, `captures`, `redirects`, `pidvar` and the unconsumed
/// argument quartet out of `cmdline` rather than cloning them.
pub(super) fn with_fields_owned(
    cmdline: CommandLine,
    fields: Vec<ShortCStr>,
    cell: &ForkCell<ShellState>,
) -> Result<CommandLine, Report<CmdError>> {
    let (fields, consumed) = consume(&cmdline, fields, cell)?;
    let mut fields = fields.into_iter();
    let command = next_command(&mut fields, cell)?;
    let ((args, args_mask, args_span, args_quoted), rest) =
        leading_args_owned(fields, cmdline, consumed)?;
    let command_mask = vec![MaskBit::Quoted; command.len()];
    Ok(CommandLine {
        prefix: rest.prefix,
        command,
        command_mask,
        command_span: Vec::new(),
        command_quoted: true,
        env_assigns: rest.env_assigns,
        args,
        args_mask,
        args_span,
        args_quoted,
        captures: rest.captures,
        redirects: rest.redirects,
        pidvar: rest.pidvar,
        bg_force: rest.bg_force,
    })
}
