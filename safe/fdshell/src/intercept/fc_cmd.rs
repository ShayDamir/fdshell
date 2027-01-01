// mutants: --include-test fdshell --include-test history --include-test xtrace

//! `fc` — the edit-then-run loop over the list task #644 owns (task #649), measured
//! against bash 5.3.20 on this host. It edits the entries the operands name (the newest
//! one by default), runs the editor as a foreground child, and runs what the editor left:
//! one entry per line, expanded, recorded and run. `parse` holds the grammar, `select` the
//! range over the list, `edit` the file and the launch, `run` the read-back loop.
//!
//! The list's own entry for this command is dropped before the edit (measured), and the
//! editor is `${FCEDIT:-${EDITOR:-vi}}` with `-e NAME` ahead of both (measured: with both
//! names unset bash runs `vi` and answers `vi: command not found` at rc 1). An **empty list**
//! still gets an editor and an empty edit file (measured: bash runs the editor on it too).

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::fc::FcError;
use crate::history;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

mod edit;
mod editor;
mod help;
mod helpers;
mod list;
mod parse;
mod run;
mod select;

/// The command's words through the argument pipeline (task #632), then the edit loop.
pub(crate) fn run_fc(
    line: &[u8],
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<FcError>> {
    helpers::validate(line, "fc", cmdline, cell)?;
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)
        .map_err(|report| report.change_context(FcError::Resolve))?;
    if crate::help_scan::short(&fields, b"lnr", b"e", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(FcError::Never)?
            .set_last_exit(2);
        return Ok(fields);
    }
    crate::xtrace::trace(b"fc", &fields, cell);
    let cfg = parse::parse(&fields)?;
    let list = history::snapshot(cell);
    let indices = select::select(&list, &cfg)?;
    if cfg.listing {
        list::lines(&list, &indices, &cfg)?;
        helpers::exit(cell, 0);
        return Ok(fields);
    }
    edit::edit_cell(&cfg, &list, &indices, cell)?;
    Ok(fields)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
