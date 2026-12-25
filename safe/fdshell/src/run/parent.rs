// mutants: -C --lib -C --test -C redirect -C --test -C redirect_scope -C --test -C cd_expand -- -E 'test(/^run::parent::/) | binary(redirect) | binary(redirect_scope) | binary(cd_expand)'
//! The parent-side handlers of a command: a user-function call, or an
//! intercepted in-process builtin. POSIX #2.4: the command's redirections apply
//! to it, and the shell's fds are put back when it finishes. A runtime failure
//! converts here for a user-function call and a non-special intercept (tasks
//! #179/#771); a special intercept keeps its abort scope only under
//! `set -o posix` (task #631).

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

/// `None`: neither handler ran, so the caller takes the forked launch path (which
/// applies its own redirections in the child); `Some(control)`: the command ran,
/// with the loop control to propagate.
pub(crate) fn run_parent(
    text: &ScriptText,
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Option<LoopControl>>, Report<CmdError>> {
    let body = crate::function_call::look_up(cmdline, cell)?;
    let name = cmdline.command.as_bytes().change_context(CmdError::Never)?;
    if body.is_none() && !crate::intercept::commands::is_intercepted(name) {
        return Ok(None);
    }
    // The scope opens before the handler, so a redirection-open failure fails the
    // command without running it (bash `cd /nope/x >f` → rc 1, no `cd`).
    // `exec`/`become` replace the process image, so they opt out of the restore.
    let scope = if body.is_some() || crate::intercept::commands::is_in_process(name) {
        match crate::redirect::Scope::open(&cmdline.redirects, cell) {
            Ok(scope) => Some(scope),
            Err(report) if failing::is_fatal(&report) => {
                failing::land_fatal(&report, cell)?;
                return Ok(Some(None));
            }
            Err(report) if failing::converts(name, body.is_some(), &report, cell) => {
                failing::fail(&report, cell)?;
                return Ok(Some(None));
            }
            Err(report) => return Err(report),
        }
    } else {
        None
    };
    let result = match &body {
        Some(body) => crate::function_call::call(text, cmdline, body, cell).map(Some),
        None => crate::intercept::try_intercept(text, cmdline, cell),
    };
    match result {
        Ok(control) => {
            if let Some(scope) = scope {
                scope.restore()?;
            }
            Ok(control)
        }
        // The handler's report is the actionable error; the restore is
        // best-effort, the same rule as `run_env::restore` on the error path.
        // A classifying report from a non-special intercept converts after the
        // restore (task #179), a special one propagates under `set -o posix`
        // (task #631). A **function's** own open converts inside the call
        // (`function_call::def_scope`), so a report that escapes the body is the
        // body's own decision — the frame propagates it whatever the bit says.
        Err(report) => {
            if let Some(scope) = scope {
                let _ = scope.restore();
            }
            if failing::is_fatal_expansion(&report) {
                // Already printed by the inner run (eval/source); propagate.
                return Err(report);
            }
            if failing::is_fatal(&report) {
                failing::land_fatal(&report, cell)?;
                return Ok(Some(None));
            }
            if body.is_none() && failing::converts(name, false, &report, cell) {
                failing::fail(&report, cell)?;
                return Ok(Some(None));
            }
            Err(report)
        }
    }
}

#[cfg(test)]
mod tests;
