// mutants: --include-test fdshell --include-test alias --include-test cd_expand --include-test colon --include-test group --include-test hash --include-test help --include-test heredoc --include-test last_arg --include-test loops --include-test pipeline --include-test positional --include-test read --include-test recvmsg --include-test redirect_scope --include-test sendmsg --include-test set_cmd --include-test set_opts --include-test shopt --include-test signalfd --include-test source --include-test strict --include-test test --include-test timeout --include-test times --include-test trap --include-test ulimit --include-test unset --include-test wait --include-test wordsplit --include-test xtrace

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{ScriptText, ShortCStr};

/// The control a handler propagates, and the **expanded** field list it consumed
/// (`None` when no substitution pipeline ran).
type Handled = (Option<LoopControl>, Option<Vec<ShortCStr>>);

/// `None`: not intercepted; `Some(control)`: handled, with the control to propagate.
pub(crate) fn try_intercept(
    text: &ScriptText,
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Option<LoopControl>>, Report<CmdError>> {
    let line = text.as_bytes().change_context(CmdError::Never)?;
    let cmd = cmdline.command.as_bytes().change_context(CmdError::Never)?;
    // Only the raw trio is traced here: `become`/`exec` replace the process
    // image (never returning) and `times` consumes no operand. Every expanding
    // handler traces its expanded fields itself, after its expansion (task #782).
    if matches!(cmd, b"become" | b"exec" | b"times") {
        crate::xtrace::trace_cmd(cmd, cmdline, cell);
    }
    let result = dispatch::dispatch(cmd, line, cmdline, text, cell)?;
    if let Some((control, expanded)) = result {
        last_arg_frame::set_intercepted_last_arg(cmdline, expanded.as_deref(), cell)?;
        Ok(Some(control))
    } else {
        Ok(None)
    }
}

/// The command's words through the word pipeline, with the `%` arm's policy the
/// family owns (task #632 R1/R2): every word expands **before** the handler
/// parses its grammar, and a family that reads an fd-variable word keeps its `%`
/// verbatim. The expansion re-borrows the `ForkCell` (`IFS`, a `$( … )` forks),
/// so it runs before any state borrow, never across one.
pub(super) fn expanded_words(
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

mod alias_cmd;
mod become_cmd;
mod bg_cmd;
mod cd;
mod colon;
pub(crate) mod commands;
mod declare;
mod dispatch;
mod envfilter;
mod envfilter_display;
mod eval_cmd;
mod exit;
mod export_fd;
pub(crate) mod exports;
mod fc_cmd;
mod fg_cmd;
mod fields;
pub(crate) mod getopts;
mod hash_cmd;
mod history_cmd;
pub(crate) mod jobs_cmd;
mod last_arg_frame;
mod let_cmd;
mod local;
mod quoting;
pub(crate) mod read;
mod recvmsg;
mod send_fd;
mod sendmsg;
mod set_cmd;
mod set_limit;
mod set_list;
mod set_positional;
mod set_scan;
mod set_short;
mod shift;
mod shopt;
mod signalfd_cmd;
mod source;
mod timeout_cmd;
mod times;
mod trap_cmd;
mod ulimit_cmd;
mod validation;
mod wait_cmd;
mod waitpid;
