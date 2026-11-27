// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The raw-mode pair, kept as the two calls the loop already makes: the enter at the
//! start of **one** prompt and the restore on every exit, before the line is handed on.
//! The snapshot is taken once per prompt and written back through the same seam op
//! (`TermiosOp`); the timing rules — one cycle per prompt, the accept restores before
//! the hand-over, hooks stay outside — are the parent's, and every exit in the session
//! tree uses this pair.

use error_stack::Report;

use crate::app::AppError;
use crate::repl::line::session::Run;
use crate::repl::line::session::seams::TermiosOp;

impl Run<'_> {
    /// Raw mode in: the snapshot first, then the editor's set on top of it — every
    /// other bit keeps the value the snapshot found.
    pub(crate) fn enter(&mut self) -> Result<(), Report<AppError>> {
        (self.seams.termios)(TermiosOp::Save)?;
        (self.seams.termios)(TermiosOp::Enter)
    }

    /// The snapshot written back, on every exit, before the line is handed on.
    pub(crate) fn restore(&mut self) -> Result<(), Report<AppError>> {
        (self.seams.termios)(TermiosOp::Restore)
    }
}
