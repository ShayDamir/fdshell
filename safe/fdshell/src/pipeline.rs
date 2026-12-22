// mutants: -C --lib -C --test -C pipeline -- -E 'test(/^pipeline::/) | binary(pipeline)'

mod child;
mod reap;
use alloc::vec::Vec;
use core::fmt::Write;
use core::iter::Iterator;

use crate::capture::Capture;
use crate::error::pipeline::PipelineError;
use crate::parse::ExpandedStage;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

pub struct CaptureChannel {
    pub capture_fd: sys::LocalFd,
    pub child_pid: sys::Pid,
    pub captures: Vec<Capture>,
}

pub fn launch_pipeline(
    cell: &ForkCell<ShellState>,
    stages: &[ExpandedStage<'_>],
    envs: &[crate::run_env::EnvAssigns],
) -> Result<
    (
        Vec<WaitStatus>,
        Vec<CaptureChannel>,
        sys::getrusage::CpuTimes,
    ),
    Report<PipelineError>,
> {
    let n = stages.len();

    let pipes = core::iter::repeat_with(|| sys::pipe::pipe2(0))
        .take(n.saturating_sub(1))
        .collect::<Result<Vec<_>, _>>()
        .change_context(PipelineError::Pipe)?;
    let mut capture_pairs = stages
        .iter()
        .map(|stage| {
            if stage.captures().is_empty() {
                Ok(None)
            } else {
                sys::net::socketpair_with_passcred().map(Some)
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .change_context(PipelineError::CaptureSocket)?;
    let mut children: Vec<(sys::Pid, sys::LocalFd)> = Vec::with_capacity(n);
    // One decision for the whole job, read before the fork loop: every stage's child
    // takes a half of the group (task #781), the parent's call below is the backstop.
    let controlled = crate::job_control::job_controlled(cell);

    for i in 0..n {
        let (child_pid, pidfd_opt) = cell.fork_pidfd().change_context(PipelineError::Pipeline)?;
        match pidfd_opt {
            None => {
                // The fork-time copy of `children` holds stages 0..i-1: `None` for the
                // leader, the first stage's pid for a later stage, which joins it.
                let leader = children.first().map(|c| c.0);
                crate::job_control::take_the_job_group(controlled, leader.as_ref());
                // bash reseeds its subshells; this fork does too (task #651).
                crate::random::reseed_after_fork(cell);
                match child::run_child(i, &pipes, &mut capture_pairs, &children, stages, envs, cell)
                {
                    Ok(code) => sys::exit(code),
                    Err(report) => {
                        let _ = writeln!(crate::io::Stderr, "{report:?}");
                        sys::exit(report.current_context().exit_code());
                    }
                }
            }
            Some(pidfd) => {
                let leader = children.first().map_or(child_pid, |c| c.0);
                crate::job_control::give_the_group(cell, &child_pid, &leader);
                children.push((child_pid, pidfd));
            }
        }
    }

    drop(pipes);

    let channels: Vec<CaptureChannel> = (0..n)
        .filter_map(|i| {
            let pair = capture_pairs.get_mut(i)?;
            let (parent_end, _child_end) = pair.take()?;
            let (ch, stage) = (children.get(i)?, stages.get(i)?);
            Some(CaptureChannel {
                capture_fd: parent_end,
                child_pid: ch.0,
                captures: stage.captures().to_vec(),
            })
        })
        .collect();

    let (statuses, times) = reap::reap_children(&children)?;

    Ok((statuses, channels, times))
}
