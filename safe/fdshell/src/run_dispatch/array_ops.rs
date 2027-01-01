// mutants: --include-test fdshell --include-test arrays --include-test redirect

use crate::error::cmd::CmdError;
use crate::parse::ParsedLine;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::Report;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

mod handlers;

use handlers::{append, empty_array, index_copy};

/// Run an fd-array statement (indexed read-out, empty init, append). Returns
/// `true` when `parsed` was an array statement; `unset %arr[%src]` is an
/// `unset` target of its own (task #290), not an array statement.
///
/// The three forms carry the statement's redirections (POSIX #2.4, task #709):
/// the scope opens **before** the handler and the fds come back at the
/// statement's end — the statement-detector shape, because the `%` forms have no
/// measured row forcing the array-assignment arm's apply-first order. The open's
/// failure converts at the dispatch arm through `failing::pass`: a bare
/// assignment is not on `run/failing/special.rs::SPECIAL`.
pub(super) fn run(
    parsed: &ParsedLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    match parsed {
        ParsedLine::AssignFdIndex(var, value, index, redirects) => {
            let scope = super::scoped::run(redirects, cell, || {
                index_copy(var, value, *index, text, cell)
            });
            landing(scope, cell)
        }
        ParsedLine::AssignArrayEmpty(var, redirects) => {
            let scope = super::scoped::run(redirects, cell, || empty_array(var, cell));
            landing(scope, cell)
        }
        ParsedLine::AppendFd(var, value, redirects) => {
            let scope = super::scoped::run(redirects, cell, || append(var, value, text, cell));
            landing(scope, cell)
        }
        _ => Ok(false),
    }
}

/// One arm's landing: the open's failure converts (`failing::pass` prints the
/// report and sets status 1), and the statement ran either way.
fn landing(
    scope: Result<(), Report<CmdError>>,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    failing::pass(b"", scope, cell)?;
    Ok(true)
}
