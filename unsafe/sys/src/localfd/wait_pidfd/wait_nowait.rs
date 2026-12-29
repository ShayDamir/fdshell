// mutants: --include-test kill

use crate::getrusage::CpuTimes;
use crate::siginfo::WaitStatus;
use crate::{LocalFd, SyscallError};

use super::status_change;

impl LocalFd {
    /// `waitid(WEXITED + WNOHANG)`: reap the pidfd's process **if it has
    /// already exited**, and answer `Ok(None)` while it is still running.
    /// Unlike [`crate::LocalFd::poll_stop_or_exit`] it
    /// carries no `WUNTRACED`, so it never consumes a stop report — a
    /// process-substitution body is not job-controlled, and only its exit
    /// (or death by signal) is a reap. On `Some` the child is reaped and its
    /// CPU times ride along; a body already reaped elsewhere answers
    /// `Err(ECHILD)`, and any other error propagates for the caller to
    /// retain on (best-effort reaping must never abort the shell).
    pub fn poll_exit(&self) -> Result<Option<(WaitStatus, CpuTimes)>, SyscallError> {
        // SAFETY: `libc::rusage` is all-integer; zeroed is valid.
        let mut raw: libc::rusage = unsafe { core::mem::zeroed() };
        let pending = self.waitid_change(libc::WEXITED + libc::WNOHANG, Some(&mut raw))?;
        match pending {
            None => Ok(None),
            Some(info) => {
                // gamma-equivalent: literal.str_to_empty on `"waitid"` -> `""`; invariant: the error string is only ever rendered on the unreachable arm above; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(literal.str_to_empty, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
                // gamma-equivalent: literal.str_to_xyzzy on `"waitid"` -> `"xyzzy"`; invariant: the error string is only ever rendered on the unreachable arm above; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(literal.str_to_xyzzy, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
                let status = status_change(&info).ok_or(SyscallError::EINVAL("waitid"))?;
                Ok(Some((status, CpuTimes::from_rusage(&raw))))
            }
        }
    }
}
