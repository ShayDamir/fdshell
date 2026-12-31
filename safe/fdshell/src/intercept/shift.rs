// mutants: --include-test fdshell --include-test positional --include-test xtrace
mod help;
use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::parse::numarg::{LEGAL_NUMBER, decimal};
use crate::state::ShellState;
use crate::substitute::PercentArm;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The word list travels back to the frame, so `$_` is the last field `shift`
/// consumed (task #632 R4).
pub(crate) fn run_shift(
    _line: &[u8],
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    // The count word is expanded before the grammar reads it (task #632 R1).
    let fields = super::expanded_words(cmdline, PercentArm::Fires, cell)?;
    if crate::help_scan::short(&fields, b"", b"", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(fields);
    }
    crate::xtrace::trace(b"shift", &fields, cell);
    // The count's numeric form is judged first (bash answers `shift abc
    // extra` with the numeric complaint), then the shared arity, then the
    // range: `shift -1 extra` is `too many arguments`, not out of range.
    let parsed = match fields.first() {
        None => None,
        Some(arg) => {
            let bytes = arg.as_bytes().change_context(CmdError::Never)?;
            Some(
                decimal(bytes, &LEGAL_NUMBER)
                    .ok_or(CmdError::InvalidArgument { arg: "shift count" })?,
            )
        }
    };
    super::fields::single(&fields, "shift")?;
    let n = match parsed {
        None => 1,
        // bash's `legal_number` bounds at the intmax range, and a negative
        // count is the "shift count out of range" rejection.
        Some(n) => Some(n)
            .filter(|n| (0..=i64::MAX as i128).contains(n))
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(CmdError::InvalidArgument { arg: "shift count" })?,
    };
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    // bash/POSIX: an `n` beyond the list is not a shift — the parameters stay put.
    if n <= state.positional.len() {
        state.shift(n);
    }
    state.set_last_exit(0);
    Ok(fields)
}
