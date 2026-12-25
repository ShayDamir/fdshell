// mutants: -C --lib -C --test -C declare -C --test -C read -C --test -C trap -C --test -C xtrace -- -E 'test(/^intercept::read::tests::/) | binary(declare) | binary(read) | binary(trap) | binary(xtrace)'

//! `read` builtin: reads one line from stdin, `-u fd`, or an fd var.
//!
//! `-t` is a one-shot `poll` gate (see `io::read_line`): bash re-polls per
//! byte, so a peer stalling mid-line past the timeout still blocks here;
//! ready data is read to completion like bash.
//!
//! Unlike bash, a ready `-t 0` reads the line; bash's `-t 0` is a readiness
//! probe that never reads.
//!
//! The `-p` prompt is drawn only when the resolved source fd is a terminal —
//! bash tests the fd it reads from (stdin, `-u <rawfd>`, or `-u %FDVAR`), not
//! stdin, and the fd is resolved before the prompt is written.
//!
//! Every word is an ordinary word (task #632 R1): the whole list goes through
//! the argument pipeline and the flags, names and the `-p` operand are parsed on
//! the **expanded fields**, as bash parses them after expansion. The pipeline
//! runs whether or not the prompt is drawn, and `$_` is the last field.
//!
//! The two option complaints — an unknown letter, a value letter with no operand
//! — are **run-time** reports at status 2 with the script running on (task #719,
//! bash's `internal_getopt`), so they never become an error report.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::optparse;
use crate::parse::CommandLine;
use crate::state::ShellState;
use sys::ScriptText;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use flags::Parsed;
use flags::SPEC;
use flags::parse_flags;
use words::expand;

/// The command's expanded field list travels back to the frame, so `$_` is the
/// last field `read` consumed (task #632 R4).
pub(crate) fn run_read(
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "read", cmdline, cell)?;
    // The expansion re-borrows the `ForkCell` (IFS, `%fd`, a `$( … )` forks), so
    // it runs **before** any state borrow, never across one (LESSONS: "Never hold
    // a ForkCell borrow across a recursive call that re-borrows").
    let fields = expand(cmdline, cell)?;
    crate::xtrace::trace(b"read", &fields, cell);

    match parse_flags(&fields)? {
        Parsed::Rejected { letter } => {
            report_pair(&optparse::rejected_message(&SPEC, letter), cell, fields)
        }
        Parsed::MissingOperand { letter } => report_pair(
            &optparse::missing_operand_message(&SPEC, letter),
            cell,
            fields,
        ),
        Parsed::Help => report_help(cell, fields),
        Parsed::Accepted { flags, operands } => {
            accepted::run(&fields, operands, &flags, text, cell)?;
            Ok(fields)
        }
    }
}

/// bash's long documentation for `--help`: written best-effort to stdout
/// (a full destination keeps bash's status 2, measured), status 2, and the
/// fields travel back unchanged so `$_` stays the last field.
fn report_help(
    cell: &ForkCell<ShellState>,
    fields: Vec<ShortCStr>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    if let Some(message) = optparse::help_message(&SPEC) {
        sys::OUT.write_all(&message).ok();
    }
    cell.borrow_mut()
        .change_context(CmdError::Read)?
        .set_last_exit(2);
    Ok(fields)
}

/// bash's pair of lines for a getopt complaint: written best-effort like every
/// builtin diagnostic, status 2, and the script runs on — the
/// `run_dispatch/unset.rs::apply` shape.
fn report_pair(
    message: &[u8],
    cell: &ForkCell<ShellState>,
    fields: Vec<ShortCStr>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    sys::ERR.write_all(message).ok();
    cell.borrow_mut()
        .change_context(CmdError::Read)?
        .set_last_exit(2);
    Ok(fields)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

mod accepted;
mod assign;
mod collect;
mod flags;
mod io;
mod line;
mod putback;
mod read_from_fd;
mod words;
