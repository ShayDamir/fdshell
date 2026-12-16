// mutants: -C --lib -C --test -C trap -C --test -C pipeline -C --test -C loops -C --test -C time -C --test -C group -- -E 'test(/^tests::run::/) | binary(trap) | binary(pipeline) | binary(loops) | binary(time) | binary(group)'

use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::ParsedLine;
use crate::state::ShellState;

mod async_job;
pub(crate) use async_job::spawn_list;
mod boundary;
mod case_exec;
mod cmd;
mod dispatch;
pub(crate) mod failing;
mod for_run;
mod group_exec;
mod if_exec;
mod parent;
mod pipeline;
mod subshell;

pub(crate) use dispatch::run_parsed;

/// Run one statement of the script text: expand it, parse it, and hand the
/// parsed form to [`run_parsed`].
pub(crate) fn run_one(
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
    background: bool,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    let text = crate::alias_expand::expand_alias(text, cell)?;
    // The brace guard's `ambiguous redirect` bail is a redirect-layer report
    // produced pre-parse, and `run_one` is the per-statement boundary: the
    // failing statement lands here (task #179) and the script continues.
    let text = match crate::brace_expand::expand(&text) {
        Ok(text) => text,
        Err(report) => {
            failing::convert(report, cell)?;
            return Ok(None);
        }
    };
    let parsed = crate::parse::parse(&text).change_context(CmdError::Parse)?;
    // A group carries its own bare-`&` flag (task #188): the parse layer sets it
    // at the closer's tail, and this is where it joins the async family. The
    // subshell's flag rides the same join (task #316).
    let background = background
        || matches!(&parsed, ParsedLine::Group(group) if group.background)
        || matches!(&parsed, ParsedLine::Subshell(sub) if sub.background);
    run_parsed(&parsed, &text, cell, background)
}
