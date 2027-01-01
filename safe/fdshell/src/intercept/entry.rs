use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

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
    let result = super::dispatch::dispatch(cmd, line, cmdline, text, cell)?;
    if let Some((control, expanded)) = result {
        super::last_arg_frame::set_intercepted_last_arg(cmdline, expanded.as_deref(), cell)?;
        Ok(Some(control))
    } else {
        Ok(None)
    }
}
