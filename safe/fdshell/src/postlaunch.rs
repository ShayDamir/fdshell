// mutants: -C --lib -C --test -C pipeline -C --test -C pipestatus -C --test -C test -- -E 'test(/^postlaunch::/) | binary(pipeline) | binary(pipestatus) | binary(test)'
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::capture::Capture;
use crate::error::launch::LaunchError;
use crate::error::pipeline::PipelineError;
use crate::parse::{CommandLine, ExpandedStage};
use crate::state::ShellState;
use sys::ScriptText;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

mod job_control;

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
) -> Result<WaitStatus, Report<LaunchError>> {
    match cmdline.pidvar {
        Some(name) => {
            state.last_bg_pid = Some(outcome.child_pid);
            state.jobs.insert_named(
                name,
                crate::task::Task {
                    pidfd: outcome.pidfd,
                    capture_fd: outcome.capture_fd,
                    child_pid: outcome.child_pid,
                    captures: cmdline.captures,
                    cmd: text.data.clone(),
                    // The launch number is stamped by `Jobs` at insert.
                    launch_seq: 0,
                },
            );
            Ok(WaitStatus::Exited(0))
        }
        None => {
            let (status, times, capture_fd, child_pid, captures) =
                if crate::job_control::job_control(state, &sys::env::getpid()) {
                    job_control::finish_the_job(cmdline, text, outcome, state)?
                } else {
                    let (status, times) = outcome
                        .pidfd
                        .wait_pidfd_rusage()
                        .change_context(LaunchError::Fork)?;
                    (
                        status,
                        times,
                        outcome.capture_fd,
                        outcome.child_pid,
                        cmdline.captures,
                    )
                };
            state.add_child_times(times);
            if let Some(capture_fd) = &capture_fd
                && let Some(arg) = crate::last_arg::recv(capture_fd, child_pid)?
            {
                state.set_last_arg(arg);
            }
            // The child's `:=` writes, committed here because the child made them
            // in its own copy of the state (task #153). The child reports after its
            // `$_`, so the drain follows the read above; with captures on the
            // command line the capture loop below is the reader of the tail, and it
            // commits each report through `state::report::consume`.
            if let Some(capture_fd) = &capture_fd {
                crate::state::report::drain(capture_fd, child_pid, &captures, state)?;
            }
            if let WaitStatus::Exited(0) = status
                && let Some(capture_fd) = capture_fd
            {
                apply_captures(capture_fd, child_pid, captures, state)
                    .change_context(LaunchError::CaptureSocket)?;
            }
            Ok(status)
        }
    }
}

pub fn run_pipeline(
    stages: &[ExpandedStage<'_>],
    cell: &ForkCell<ShellState>,
    envs: &[crate::run_env::EnvAssigns],
) -> Result<Vec<WaitStatus>, Report<PipelineError>> {
    let (statuses, channels, times) = crate::pipeline::launch_pipeline(cell, stages, envs)?;
    let mut state = cell.borrow_mut().change_context(PipelineError::Pipeline)?;
    state.add_child_times(times);
    if let Some(WaitStatus::Exited(0)) = statuses.last() {
        for ch in channels {
            apply_captures(ch.capture_fd, ch.child_pid, ch.captures, &mut state)
                .change_context(PipelineError::Pipeline)?;
        }
    }
    Ok(statuses)
}
