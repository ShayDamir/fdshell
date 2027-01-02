// mutants: --include-test fdshell --include-test wait
use super::{Kind, PollEntry, ReleaseKey, events};
use crate::error::wait::WaitError;
use crate::parse::wait_block::FdRef;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::Report;

/// Expand a pattern's fd reference into one poll entry per concrete descriptor.
pub(super) fn resolve(
    ref_: &FdRef,
    arm: usize,
    kind: Kind,
    state: &ShellState,
) -> Result<Vec<PollEntry>, Report<WaitError>> {
    let finished = matches!(kind, Kind::Finished);
    let mut out = Vec::new();
    match ref_ {
        FdRef::Var(name) => {
            let fd = state
                .fds
                .get(name)
                .ok_or(WaitError::NoFd { name: name.clone() })?;
            let (e, m) = events(kind, false);
            out.push(PollEntry::new(
                fd.fd.as_raw(),
                e,
                m,
                arm,
                ReleaseKey::Var(name.clone()),
                finished,
            ));
        }
        FdRef::Array(name) => {
            let arr = state
                .arrays
                .get(name)
                .ok_or(WaitError::NotAnArray { name: name.clone() })?;
            let (e, m) = events(kind, false);
            for ent in arr.iter() {
                let key = ReleaseKey::Array {
                    arr: name.clone(),
                    source: ent.source.clone(),
                };
                out.push(PollEntry::new(ent.fd.as_raw(), e, m, arm, key, finished));
            }
        }
        FdRef::Task(name) => {
            let task = state
                .jobs
                .get_named(name)
                .ok_or(WaitError::TaskNotFound { name: name.clone() })?;
            let (e, m) = events(kind, true);
            out.push(PollEntry::new(
                task.pidfd.as_raw(),
                e,
                m,
                arm,
                ReleaseKey::Task(name.clone()),
                true,
            ));
        }
    }
    // Every `finished` arm also sees the nameless `&` jobs (task #351): the
    // pidfd-ready events are the named task's, and the entry carries
    // `finished = true`, so finalization never keeps and `apply_release`
    // no-ops. With several `finished` arms the first one claims a nameless
    // fire: entries land in arm order and `run_round` marks only the first
    // ready entry per raw fd, so each pidfd dispatches at most one arm per
    // round.
    if finished {
        let (e, m) = events(Kind::Finished, true);
        for (pid, pidfd) in state.jobs.anon_pidfds() {
            out.push(PollEntry::new(
                pidfd.as_raw(),
                e,
                m,
                arm,
                ReleaseKey::Anon(pid),
                true,
            ));
        }
    }
    // A descriptor with a live arm child stays out of the poll set (task
    // #49): the child owns consumption of `%?`, and the kernel buffers
    // unread data, so no readiness is lost. The pending record is the
    // reentrancy guard — no round re-dispatches a raw an arm still owns.
    out.retain(|e| !state.pending_arms.iter().any(|p| p.raw == Some(e.raw)));
    Ok(out)
}
