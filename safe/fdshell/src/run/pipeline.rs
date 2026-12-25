// mutants: -C --lib -C --test -C pipeline -C --test -C pipestatus -- -E 'test(/^run::/) | binary(pipeline) | binary(pipestatus)'
//! The pipeline path: expand every stage's word 0, then launch the whole
//! pipeline (a pipeline is one launch, so its stages expand together).

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::Pipeline;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

pub(crate) fn run_pipeline(
    pipeline: &Pipeline,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // Word 0 first, with the shell's own `IFS`: a stage's scoped `IFS` applies
    // in its child, after its args were split (as in the simple-command path).
    let stages =
        crate::run::failing::gate(crate::command_word::expand_pipeline(pipeline, cell), cell)?;
    let envs =
        crate::run::failing::gate(crate::run_env::expand_pipeline(&stages, text, cell), cell)?;
    // `run_pipeline` owns the pipeline frame, so a failed capture reports the
    // `CaptureError` itself (STYLE §4.7, §4.16; task #528).
    let statuses = crate::postlaunch::run_pipeline(&stages, cell, &envs)?;
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.record_pipeline_statuses(statuses);
    Ok(None)
}
