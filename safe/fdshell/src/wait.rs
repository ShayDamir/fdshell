// mutants: --include-test fdshell --include-test wait --include-test trap

mod arm;
pub(crate) mod pending;
pub(crate) mod ready;
pub(crate) mod round;

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::error::wait::WaitError;
use crate::loop_control::LoopControl;
use crate::parse::wait_block::WaitBlock;
use crate::run::failing;
use crate::state::ShellState;

use arm::dispatch;
use round::build;

/// Run one `wait` round: poll the block's fds, dispatch a forked arm child per
/// ready descriptor (or the `after` arms on timeout), and apply keep/release.
pub(crate) fn run_wait(
    block: &WaitBlock,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // The redirections written after the block's `done` apply to the whole poll
    // round (task #298 — family consistency: bash has no `wait` block twin). A
    // failing open lands as the round's status 1 and the script continues
    // (task #179).
    let scope = match crate::redirect::Scope::open(&block.redirects, cell) {
        Ok(scope) => scope,
        Err(report) => {
            failing::convert(report, cell)?;
            return Ok(None);
        }
    };
    scope.run(|| run_round(block, cell))
}

/// The round proper: poll the block's fds, dispatch a forked arm child per ready
/// descriptor (or the `after` arms on timeout), and finalize any pending arm
/// whose pidfd is ready. Dispatching does not reap (task #49): `$?` is the
/// last arm *finalized* this round, or 0 when none was.
fn run_round(
    block: &WaitBlock,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    let mut pollset = build(block, cell).change_context(CmdError::Wait)?;
    let ready = poll_round(&mut pollset.entries, pollset.timeout).change_context(CmdError::Wait)?;
    let mut last = 0i32;
    let mut arm_control: Option<LoopControl> = None;
    let first = ready::first_ready(&pollset.entries);
    for (idx, e) in pollset.entries.iter().enumerate() {
        if e.revents & e.ready_mask == 0 || !first.get(idx).copied().unwrap_or(false) {
            continue;
        }
        if e.reap {
            let (code, control) =
                arm::finalize::finalize_pending(e.raw, cell).change_context(CmdError::Wait)?;
            if let Some(code) = code {
                last = code;
            }
            if let Some(control) = control {
                arm_control = Some(control);
            }
            continue;
        }
        let arm = block.arms.get(e.arm).ok_or(CmdError::Never)?;
        dispatch(arm, Some(e.raw), &e.release, e.finished, cell).change_context(CmdError::Wait)?;
    }
    if ready == 0 {
        for ai in pollset.after_arms.iter() {
            let arm = block.arms.get(*ai).ok_or(CmdError::Never)?;
            let none = round::ReleaseKey::None;
            dispatch(arm, None, &none, false, cell).change_context(CmdError::Wait)?;
        }
    }
    // Boundary after the round's polls and arm dispatches; the plan places it
    // before `set_last_exit`, and the round now returns what a running action
    // raises (a `break` inside an action reaches the block's own loop level).
    let trap_control = crate::trap_exec::run_pending(cell)?;
    // An arm's control was clamped at dispatch time, but this finalizing
    // round may run at a shallower depth; re-clamp to the current depth
    // (drop it at depth 0) so a stray `Break` never reaches the top level.
    let arm_control = match arm_control {
        Some(LoopControl::Break(n)) => clamp(n, cell)?.map(LoopControl::Break),
        Some(LoopControl::Continue(n)) => clamp(n, cell)?.map(LoopControl::Continue),
        other => other,
    };
    let mut s = cell.borrow_mut().change_context(CmdError::Never)?;
    s.set_last_exit(last);
    Ok(trap_control.or(arm_control))
}

/// Clamp a control count to the current `loop_depth`: `None` at depth 0,
/// otherwise `min(n, depth)`.
fn clamp(n: u32, cell: &ForkCell<ShellState>) -> Result<Option<u32>, Report<CmdError>> {
    let depth = cell.borrow().change_context(CmdError::Never)?.loop_depth;
    Ok((depth > 0).then(|| n.min(depth)))
}

/// Poll the round's descriptors once and record each descriptor's `revents`.
fn poll_round(entries: &mut [round::PollEntry], timeout: i32) -> Result<usize, Report<WaitError>> {
    let mut fds: Vec<sys::poll::PollFd> = entries
        .iter()
        .map(|e| sys::poll::PollFd::new(e.raw, e.events))
        .collect();
    let n = sys::poll::poll(&mut fds, timeout).change_context(WaitError::Poll)?;
    for (fd, e) in fds.iter().zip(entries.iter_mut()) {
        e.revents = fd.revents;
    }
    Ok(n)
}

#[cfg(test)]
mod tests;
