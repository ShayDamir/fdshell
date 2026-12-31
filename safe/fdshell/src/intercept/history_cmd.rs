// mutants: --include-test fdshell --include-test history --include-test xtrace

//! `history` — the reader and mutator of the list task #644 owns (task #649), measured
//! against bash 5.3.20 on this host. It lists the list in the list's own numbering (the
//! numbers `!n` draws), and the explicit flags clear, delete, push and write/read
//! `HISTFILE`; the entry policy — recording, `HISTSIZE`, `HISTCONTROL` — is not restated
//! here, the mutators in [`crate::history::commands`] own it. `parse` holds the grammar,
//! `display` the rendered line. `builtin`/`command` prefixes run (measured: bash answers
//! rc 0 for both), so only the capture check applies.

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::error::cmd::history::HistoryError;
use crate::history::commands;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

mod act;
mod display;
mod files;
mod help;
mod parse;
mod spec;
mod words;

/// The command's words through the argument pipeline (task #632), then the grammar.
pub(crate) fn run_history(
    line: &[u8],
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<HistoryError>> {
    validate(line, "history", cmdline, cell)?;
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)
        .map_err(|report| report.change_context(HistoryError::Resolve))?;
    // `p` is in the help letter set only: bash's usage names `history -ps`,
    // so `-p`/`-ps` before `--help` answer help, but `-p` itself stays the
    // pre-existing invalid-option answer (task #875, finding 4).
    if crate::help_scan::short(&fields, b"cdsanrwp", b"d", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(HistoryError::Never)?
            .set_last_exit(2);
        return Ok(fields);
    }
    crate::xtrace::trace(b"history", &fields, cell);
    let action = parse::parse(&fields)?;
    apply(&action, cell)?;
    cell.borrow_mut()
        .change_context(HistoryError::Never)?
        .set_last_exit(0);
    Ok(fields)
}

/// The shared check answers with `CmdError` and only the capture variant is reachable
/// here, so that one is carried and anything else is an invariant violation (STYLE §4.10).
fn validate(
    line: &[u8],
    command: &'static str,
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<HistoryError>> {
    super::validation::validate_intercept_no_builtin_traced(line, command, cmdline, cell).map_err(
        |report| match *report.current_context() {
            CmdError::CapturesNotSupported { command } => {
                report.change_context(HistoryError::CapturesNotSupported { command })
            }
            _ => report.change_context(HistoryError::Never),
        },
    )
}

/// One action against the list; every arm answers rc 0 unless it failed.
fn apply(action: &parse::Action, cell: &ForkCell<ShellState>) -> Result<(), Report<HistoryError>> {
    match action {
        parse::Action::List(count) => act::list(cell, *count),
        parse::Action::Clear => {
            commands::clear(cell);
            Ok(())
        }
        parse::Action::Delete { start, end } => act::delete(cell, *start, *end),
        parse::Action::Push(operands) => {
            commands::push(cell, operands);
            Ok(())
        }
        parse::Action::File { kind, path } => files::file(cell, *kind, path.as_ref()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
