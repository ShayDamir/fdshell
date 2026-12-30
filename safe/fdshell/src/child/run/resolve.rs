use crate::error::child_process::ChildProcessError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::substitute::substitute_args;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// Substitute the command's arguments and report `$_` on the report socket.
/// The plain launch arms the recorder before this runs, so the first
/// `report::flush` here (when `plain_launch`) reports every write the
/// expansion made; the second flush, after the arm runs, stays in
/// `child_main` (task #721).
pub(super) fn resolve(
    cmdline: &CommandLine,
    cmd_name: &ShortCStr,
    report_sock: Option<&sys::LocalFd>,
    plain_launch: bool,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ChildProcessError>> {
    let resolved = match substitute_args(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        cell,
    ) {
        Ok(resolved) => resolved,
        Err(report) => {
            // A nounset / `:?` leaf is fatal to the run (task #798): tag the
            // report socket so the parent aborts instead of continuing on
            // the bare exit code. The report still returns as today, so the
            // launch prints it exactly once.
            if crate::run::failing::is_fatal_resolve(&report)
                && let Some(sock) = &report_sock
            {
                let _ = crate::fatal::send(sock);
            }
            return Err(report.change_context(ChildProcessError::SubstituteFailed));
        }
    };
    if let Some(sock) = &report_sock {
        let last = crate::last_arg::last_word(&resolved, cmd_name);
        crate::last_arg::send(sock, &last).change_context(ChildProcessError::LastArgSend)?;
        if plain_launch {
            crate::state::report::flush(cell, sock)?;
        }
    }
    Ok(resolved)
}
