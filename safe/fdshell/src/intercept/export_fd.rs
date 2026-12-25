// mutants: -C --lib -C --test -C fdcontract -C --test -C xtrace -- -E 'binary(fdcontract) | binary(xtrace)'
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

pub(crate) fn run_export_fd(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin_traced(line, "export_fd", cmdline, cell)?;
    // The words expand before the grammar reads them (task #632 R1); the `%`
    // arm is off — `%var` is an fd-variable word (R2).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)?;
    crate::xtrace::trace(b"export_fd", &fields, cell);

    let state = cell.borrow().change_context(CmdError::Never)?;
    let status = match crate::child::fdpass::export_fd(&fields, &state) {
        Ok(_) => WaitStatus::Exited(0),
        Err(report) => WaitStatus::Exited(match report.current_context() {
            crate::error::fdpass::FdPassError::SendFailed
            | crate::error::fdpass::FdPassError::Cloexec => sys::errno::EIO,
            crate::error::fdpass::FdPassError::NotFound
            | crate::error::fdpass::FdPassError::InvalidName
            | crate::error::fdpass::FdPassError::MissingArg => sys::errno::EINVAL,
        }),
    };
    drop(state);

    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(status.exit_code());
    Ok(fields)
}
