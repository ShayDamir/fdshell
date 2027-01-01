use crate::error::cmd::CmdError;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The command's words through the word pipeline, with the `%` arm's policy the
/// family owns (task #632 R1/R2): every word expands **before** the handler
/// parses its grammar, and a family that reads an fd-variable word keeps its `%`
/// verbatim. The expansion re-borrows the `ForkCell` (`IFS`, a `$( … )` forks),
/// so it runs before any state borrow, never across one.
pub(crate) fn expanded_words(
    cmdline: &crate::parse::CommandLine,
    percent: crate::substitute::PercentArm,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    crate::substitute::substitute_args_percent(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        percent,
        cell,
    )
    .change_context(CmdError::Resolve)
}
