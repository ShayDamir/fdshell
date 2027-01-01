use crate::error::cmd::CmdError;
use crate::error::cmd::fc::FcError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use error_stack::Report;
use sys::fork_cell::ForkCell;

/// The shared check answers with `CmdError` and only the capture variant is reachable
/// here, so that one is carried and anything else is an invariant violation (STYLE §4.10).
pub(super) fn validate(
    line: &[u8],
    command: &'static str,
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<FcError>> {
    super::super::validation::validate_intercept_no_builtin_traced(line, command, cmdline, cell)
        .map_err(|report| match *report.current_context() {
            CmdError::CapturesNotSupported { command } => {
                report.change_context(FcError::CapturesNotSupported { command })
            }
            _ => report.change_context(FcError::Never),
        })
}

/// The command's own status (measured: rc 0 for a bare empty list, rc 1 for a failed edit).
pub(super) fn exit(cell: &ForkCell<ShellState>, code: i32) {
    if let Ok(mut state) = cell.borrow_mut() {
        state.set_last_exit(code);
    }
}
