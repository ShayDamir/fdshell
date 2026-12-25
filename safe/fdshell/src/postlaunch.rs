// mutants: -C --lib -C --test -C pipeline -C --test -C pipestatus -C --test -C test -C --test -C job_control -- -E 'test(/^postlaunch::/) | binary(pipeline) | binary(pipestatus) | binary(test) | binary(job_control)'
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::capture::Capture;
use crate::error::cmd::CmdError;
use crate::parse::{CommandLine, ExpandedStage};
use crate::state::ShellState;
use sys::ScriptText;
use sys::fork_cell::ForkCell;
use sys::getrusage::CpuTimes;
use sys::siginfo::WaitStatus;

mod job_control;
mod pidvar;

/// What a finished foreground wait hands to `finish_cmd`: the status, the child's CPU
/// times, its capture channel, its pid, and the captures to apply. `job_control` builds
/// it for both modes; a stop the shell reported keeps its parts in the table and hands
/// back nothing.
type Finished = (
    WaitStatus,
    CpuTimes,
    Option<sys::LocalFd>,
    sys::Pid,
    Vec<Capture>,
);

fn apply_captures(
    capture_fd: sys::LocalFd,
    child_pid: sys::Pid,
    captures: Vec<Capture>,
    state: &mut ShellState,
) -> Result<(), error_stack::Report<crate::error::capture::CaptureError>> {
    crate::capture::capture_and_commit(capture_fd, child_pid, captures, state)
}

pub fn finish_cmd(
    cmdline: CommandLine,
    outcome: crate::launch::LaunchOutcome,
    text: &ScriptText,
    state: &mut ShellState,
) -> Result<WaitStatus, Report<CmdError>> {
    match cmdline.pidvar {
        Some(name) => pidvar::run(name, cmdline.captures, outcome, text, state),
        None => {
            let (status, times, capture_fd, child_pid, captures) =
                job_control::finish_the_wait(cmdline, text, outcome, state)
                    .change_context(CmdError::Launch)?;
            state.add_child_times(times);
            // The first message is `$_` — or the fatal tag (task #798): a
            // nounset / `:?` failure in the child already printed its report,
            // so the run ends here with status 1 and no second print.
            if let Some(capture_fd) = &capture_fd {
                match crate::fatal::first(capture_fd, child_pid).change_context(CmdError::Launch)? {
                    Some(crate::fatal::First::Fatal) => {
                        state.set_last_exit(1);
                        return Err(Report::new(CmdError::FatalExpansion));
                    }
                    Some(crate::fatal::First::Word(arg)) => state.set_last_arg(arg),
                    None => {}
                }
            }
            // The child's `:=` writes, committed here because the child made them
            // in its own copy of the state (task #153). The child reports after its
            // `$_`, so the drain follows the read above; with captures on the
            // command line the capture loop below is the reader of the tail, and it
            // commits each report through `state::report::consume`.
            if let Some(capture_fd) = &capture_fd {
                crate::state::report::drain(capture_fd, child_pid, &captures, state)
                    .change_context(CmdError::Launch)?;
            }
            // The capture layer owns its own frame: the socketpair was created, so a
            // failed capture reports the `CaptureError` itself under the launch frame
            // and never a middle frame naming a step that did not fail (STYLE §4.7,
            // §4.16; task #528).
            if let WaitStatus::Exited(0) = status
                && let Some(capture_fd) = capture_fd
            {
                apply_captures(capture_fd, child_pid, captures, state)
                    .change_context(CmdError::Launch)?;
            }
            Ok(status)
        }
    }
}

pub fn run_pipeline(
    stages: &[ExpandedStage<'_>],
    cell: &ForkCell<ShellState>,
    envs: &[crate::run_env::EnvAssigns],
) -> Result<Vec<WaitStatus>, Report<CmdError>> {
    let (statuses, channels, times) =
        crate::pipeline::launch_pipeline(cell, stages, envs).change_context(CmdError::Pipeline)?;
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.add_child_times(times);
    if let Some(WaitStatus::Exited(0)) = statuses.last() {
        for ch in channels {
            // The capture layer owns its own frame here too (STYLE §4.7, §4.16).
            apply_captures(ch.capture_fd, ch.child_pid, ch.captures, &mut state)
                .change_context(CmdError::Pipeline)?;
        }
    }
    Ok(statuses)
}
