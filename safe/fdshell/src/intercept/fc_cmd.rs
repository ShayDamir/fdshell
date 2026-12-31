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

use crate::error::cmd::CmdError;
use crate::error::cmd::fc::FcError;
use crate::history;
use crate::history::commands;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

mod edit;
mod editor;
mod help;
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
    validate(line, "fc", cmdline, cell)?;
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
        exit(cell, 0);
        return Ok(fields);
    }
    edit_cell(&cfg, &list, &indices, cell)?;
    Ok(fields)
}

/// The shared check answers with `CmdError` and only the capture variant is reachable
/// here, so that one is carried and anything else is an invariant violation (STYLE §4.10).
fn validate(
    line: &[u8],
    command: &'static str,
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<FcError>> {
    super::validation::validate_intercept_no_builtin_traced(line, command, cmdline, cell).map_err(
        |report| match *report.current_context() {
            CmdError::CapturesNotSupported { command } => {
                report.change_context(FcError::CapturesNotSupported { command })
            }
            _ => report.change_context(FcError::Never),
        },
    )
}

/// The edit half: the command's own entry leaves the list, the selection goes to the file,
/// the editor runs, and what it leaves is run. An editor that fails answers rc 1 and runs
/// nothing (measured); an empty edit answers rc 0.
fn edit_cell(
    cfg: &parse::Fc,
    list: &[ShortCStr],
    indices: &[usize],
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<FcError>> {
    commands::pop_last(cell);
    let temp = edit::open(&select::payload(list, indices), cell)?;
    let status = edit::run(&editor::name(cfg, cell)?, &temp, cell)?;
    if status != 0 {
        edit::unlink(&temp);
        exit(cell, 1);
        return Ok(());
    }
    let outcome = run::back(&temp, cell);
    edit::unlink(&temp);
    let ran = outcome?;
    if !ran {
        exit(cell, 0);
    }
    Ok(())
}

/// The command's own status (measured: rc 0 for a bare empty list, rc 1 for a failed edit).
fn exit(cell: &ForkCell<ShellState>, code: i32) {
    if let Ok(mut state) = cell.borrow_mut() {
        state.set_last_exit(code);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
