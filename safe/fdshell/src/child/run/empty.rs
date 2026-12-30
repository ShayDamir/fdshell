use crate::child::Command;
use crate::error::child_process::ChildProcessError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The gate of the empty-word-list arm: the command's word list is empty and
/// the name was omitted, so the redirections just applied are the command.
/// `cmd.name.is_empty() && args.is_empty()` carries its directive with it.
pub(super) fn is_empty_word_list(
    cmd: &Command,
    args: &[ShortCStr],
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<ChildProcessError>> {
    // gamma-equivalent: logical.and_remove_right on `cmd.name.is_empty() && args.is_empty()` -> `(cmd.name.is_empty())`; invariant: pipeline expansion promotes the first field to the name, so an empty name never coexists with operand words; the args check is defensive
    // #[gamma::skip(logical.and_remove_right, reason = "pipeline expansion promotes the first field to the name, so an empty name never coexists with operand words; the args check is defensive", tag = "equivalent")]
    Ok(cmd.name.is_empty() && args.is_empty() && omits_the_name(cmdline, cell)?)
}

/// The gate of the empty-word-list arm, the same union as `run/cmd.rs`'s: the
/// parse-built operator word 0 (`command_quoted == false`, task #303) or a word
/// whose expansion produced **no field** ([`ShellState::word0_vanished`],
/// task #426). A quoted empty word is a word — a lookup (bash 127).
fn omits_the_name(
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<ChildProcessError>> {
    let state = cell
        .borrow()
        .change_context(ChildProcessError::BorrowFailed)?;
    Ok(state.word0_vanished || !cmdline.command_quoted)
}

/// The arm's status: the last command substitution performed for this command,
/// or 0 when none ran (POSIX #2.9.1).
pub(super) fn recorded_status(
    cell: &ForkCell<ShellState>,
) -> Result<i32, Report<ChildProcessError>> {
    let state = cell
        .borrow()
        .change_context(ChildProcessError::BorrowFailed)?;
    Ok(state
        .last_substitution
        .as_ref()
        .map_or(0, |s| s.exit_code()))
}
