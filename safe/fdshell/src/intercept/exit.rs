// mutants: --include-test fdshell --include-test trap --include-test history --include-test xtrace

mod help;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::parse::numarg::{LEGAL_NUMBER, decimal};
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::fork_cell::ForkCell;

/// The word list travels back to the frame, so `$_` is the last field `exit`
/// consumed (task #632 R4).
pub(crate) fn run_exit(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "exit", cmdline, cell)?;
    // The code word is expanded before the grammar reads it (task #632 R1).
    let fields = super::expanded_words(cmdline, PercentArm::Fires, cell)?;
    crate::xtrace::trace(cmdline.command.as_bytes().unwrap_or(&[]), &fields, cell);

    if crate::help_scan::short(&fields, b"", b"", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(fields);
    }
    // The word's numeric form is judged before the arity: bash answers
    // `exit abc extra` with the numeric complaint, not `too many arguments`.
    let parsed = match fields.first() {
        Some(arg) => {
            let bytes = arg.as_bytes().change_context(CmdError::Never)?;
            Some(
                decimal(bytes, &LEGAL_NUMBER)
                    .ok_or(CmdError::InvalidArgument { arg: "exit code" })?,
            )
        }
        None => None,
    };
    // Arity is the shared grammar (task #926): the error fires before the
    // trap, the history write and `sys::exit` below.
    super::fields::single(&fields, "exit")?;
    let code = match parsed {
        Some(code) => code,
        None => {
            let state = cell.borrow().change_context(CmdError::Never)?;
            state.last_status.exit_code() as i128
        }
    };
    // Exit statuses are taken modulo 256, as bash does: `exit 256` exits 0,
    // `exit 999` exits 231, `exit -1` exits 255.
    let code = code.rem_euclid(256);
    let code = i32::try_from(code).change_context(CmdError::Never)?;
    // The EXIT trap runs at most once per shell before the process ends
    // (bash measured), so an `exit` raised from inside a trap action exits
    // with its status without re-entering the trap.
    crate::trap_exec::run_exit_trap(cell)?;
    // The history file is written after the trap, on this path too — measured: the trap
    // sees the old file, the write is the last thing the shell does (task #644).
    crate::history::write_at_exit(cell);
    sys::exit(code);
}
