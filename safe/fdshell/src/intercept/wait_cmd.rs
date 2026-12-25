// mutants: -C --lib -C --test -C wait -C --test -C pipestatus -C --test -C xtrace -- -E 'test(/^intercept::/) | test(/^task::/) | binary(wait) | binary(pipestatus) | binary(xtrace)'
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// POSIX `wait [pid…]` — reap background tasks by pid (all tasks when no
/// argument) and set `$?` to the last reaped exit status.
///
/// The substituted list travels back to the frame, so `$_` is the last
/// **expanded** pid — the pid string bash reports for `wait $!`.
pub(crate) fn run_wait(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin_traced(line, "wait", cmdline, cell)?;
    // Expand the args so `wait $!` sees the pid, not the literal `$!`.
    let substituted = crate::substitute::substitute_args(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    crate::xtrace::trace(b"wait", &substituted, cell);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let status =
        crate::task::posix_wait(&substituted, &mut state).change_context(CmdError::Task)?;
    state.record_status(status);
    Ok(Some(substituted))
}
