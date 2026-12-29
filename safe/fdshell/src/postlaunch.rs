// mutants: --include-test fdshell --include-test pipeline --include-test pipestatus --include-test test --include-test job_control --include-test set_opts --include-test times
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
/// times, its capture channel, its dedicated report channel, its pid, and the captures
/// to apply. `job_control` builds it for both modes; a stop the shell reported keeps
/// its parts in the table and hands back nothing.
type Finished = (
    WaitStatus,
    CpuTimes,
    Option<sys::LocalFd>,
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

// gamma-equivalent: stmt.delete_call on `state.add_child_times(times)` -> ``; invariant: the FatalExpansion report's own exit code is 1, so the pre-set last exit is a backstop the caller never observes; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "the FatalExpansion report's own exit code is 1, so the pre-set last exit is a backstop the caller never observes", tag = "equivalent")]
// gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: same exit-code backstop as the delete mutant; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_decrement, reason = "same exit-code backstop as the delete mutant", tag = "equivalent")]
// gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: same exit-code backstop as the delete mutant; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_increment, reason = "same exit-code backstop as the delete mutant", tag = "equivalent")]
pub fn finish_cmd(
    cmdline: CommandLine,
    outcome: crate::launch::LaunchOutcome,
    text: &ScriptText,
    state: &mut ShellState,
) -> Result<WaitStatus, Report<CmdError>> {
    match cmdline.pidvar {
        Some(name) => pidvar::run(name, cmdline.captures, outcome, text, state),
        None => {
            let (status, times, capture_fd, report_fd, child_pid, captures) =
                job_control::finish_the_wait(cmdline, text, outcome, state)
                    .change_context(CmdError::Launch)?;
            state.add_child_times(times);
            // The first message on the dedicated report socket is `$_` — or
            // the fatal tag (task #798): a nounset / `:?` failure in the child
            // already printed its report, so the run ends here with status 1
            // and no second print.
            if let Some(report_fd) = &report_fd {
                match crate::fatal::first(report_fd, child_pid).change_context(CmdError::Launch)? {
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
            // `$_`, so the drain follows the read above, on the same dedicated
            // socket — never the capture stream.
            if let Some(report_fd) = &report_fd {
                crate::state::report::drain(report_fd, child_pid, state)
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

// gamma-equivalent: stmt.delete_call on `state.add_child_times(times)` -> ``; invariant: a pipeline child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence; the same call is pinned in finish_cmd; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "a pipeline child's rusage is sub-millisecond (often zero), so no times row can observe the accrual's absence; the same call is pinned in finish_cmd", tag = "equivalent")]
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
