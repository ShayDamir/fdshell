// mutants: -C --lib -C --test -C pipeline -C --test -C pipestatus -- -E 'test(/^pipeline::/) | binary(pipeline) | binary(pipestatus)'

use alloc::vec::Vec;

use crate::error::pipeline::PipelineError;
use error_stack::{Report, ResultExt};
use sys::siginfo::WaitStatus;

/// Reap every pipeline child: the statuses **in stage order** (bash's
/// `PIPESTATUS` order — the last one is the pipeline's result), and the CPU times
/// of all of them accumulated for `times`. A stage whose reap fails adds neither
/// a status nor a time, as before (task #652).
pub(crate) fn reap_children(
    children: &[(sys::Pid, sys::LocalFd)],
) -> Result<(Vec<WaitStatus>, sys::getrusage::CpuTimes), Report<PipelineError>> {
    let last = children.last().ok_or(PipelineError::Pipeline)?;
    let (status, mut times) = last
        .1
        .wait_pidfd_rusage()
        .change_context(PipelineError::Pipeline)?;
    let mut statuses: Vec<WaitStatus> = Vec::with_capacity(children.len());
    for ch in children.iter().take(children.len().saturating_sub(1)) {
        if let Ok((status, t)) = ch.1.wait_pidfd_rusage() {
            statuses.push(status);
            times.utime = times.utime.saturating_add(t.utime);
            times.stime = times.stime.saturating_add(t.stime);
        }
    }
    statuses.push(status);
    Ok((statuses, times))
}
