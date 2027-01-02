// mutants: --include-test fdshell --include-test local --include-test xtrace
//! `local NAME[=value] …` — string variables scoped to the current function
//! call. A value is expanded with `substitute_arg` and the value word's own
//! quote mask (no IFS splitting, no globbing — the bare-assignment rule, as
//! `run_dispatch/assign_str.rs`), and a glued `NAME=(…)` region is one operand
//! whose elements go through the argument pipeline (task #800). A bare `NAME`
//! declares the variable unset for the call; `local` with no arguments lists the
//! call's locals.
//!
//! The shadowed values are restored when the function call returns
//! (`state/frames.rs`), which is why `local` is legal only inside a function.
//!
//! Each operand's name is judged by the identifier rule of `crate::ident`
//! (task #699): a rejected name prints bash's line, leaves no shadow and no
//! store behind, the call's other operands are still applied in order, and the
//! status becomes 1 while the script keeps running. The empty / `%` /
//! leading-`-` names keep the house report of `expand.rs::bad_name`. The
//! `+=` append form is task #776's: a first touch starts from nothing, a
//! repeat touch appends onto the frame's value.

mod apply;
mod expand;
mod fd;
mod help;
mod list;

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::fork_cell::ForkCell;
use sys::{ScriptText, ShortCStr};

use crate::array_operand::consumed_word;
use crate::error::cmd::CmdError;
use crate::error::cmd::local::LocalError;
use crate::parse::CommandLine;
use crate::state::ShellState;

pub(crate) fn run_local(
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<LocalError>> {
    to_local(super::validation::validate_intercept_no_builtin_traced(
        line, "local", cmdline, cell,
    ))?;
    let help = crate::help_scan::short(&cmdline.args, b"aAfFgiIlnrtuxp", b"", b"");
    // A first-word `--help` bypasses the in-function gate (bash prints
    // the documentation outside a function too, measured); a `--help`
    // after option words is gated like any other `local` form, so
    // `local -p --help` outside a function answers the gate error.
    let first_word_help = cmdline
        .args
        .first()
        .is_some_and(|arg| arg.eq_bytes(b"--help"));
    // A shared borrow, scoped so it is dropped before any later borrow.
    let in_frame = cell.borrow().change_context(LocalError::Never)?.in_frame();
    if help && (first_word_help || in_frame) {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(LocalError::Never)?
            .set_last_exit(2);
        return Ok(Some(Vec::new()));
    }
    if !in_frame {
        crate::xtrace::trace_cmd(b"local", cmdline, cell);
        bail!(LocalError::OutsideFunction);
    }
    if cmdline.args.is_empty() {
        crate::xtrace::trace_cmd(b"local", cmdline, cell);
        list::list_locals(cell)?;
        return Ok(Some(Vec::new()));
    }
    let operands = expand::operands(cmdline, text, cell)?;
    let consumed: Vec<ShortCStr> = operands.iter().map(consumed_word).collect();
    crate::xtrace::trace(b"local", &consumed, cell);
    let mut state = cell.borrow_mut().change_context(LocalError::Never)?;
    let mut rejected = false;
    for operand in &operands {
        rejected |= apply::apply(&mut state, operand)?;
    }
    state.set_last_exit(if rejected { 1 } else { 0 });
    Ok(Some(consumed))
}

/// Map a `CmdError` report from a shared helper to this handler's own
/// error type, preserving the frames the bridge names back.
fn to_local<T>(result: Result<T, Report<CmdError>>) -> Result<T, Report<LocalError>> {
    result.map_err(|report| {
        let next = match report.current_context() {
            CmdError::Never => LocalError::Never,
            CmdError::Resolve => LocalError::Resolve,
            CmdError::BuiltinKeywordNotSupported { command } => {
                LocalError::BuiltinKeywordNotSupported { command }
            }
            CmdError::CapturesNotSupported { command } => {
                LocalError::CapturesNotSupported { command }
            }
            CmdError::ListingWriteFailed(_) => LocalError::WriteFailed,
            _ => LocalError::Failed,
        };
        report.change_context(next)
    })
}

#[cfg(test)]
mod tests;
