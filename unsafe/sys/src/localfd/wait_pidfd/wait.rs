// mutants: --include-test kill --include-test pidfd_send_signal --include-test sigaction

use crate::getrusage::CpuTimes;
use crate::siginfo::{SigInfo, WaitStatus};
use crate::{LocalFd, SyscallError, cvt};
use libc::EINTR;

use super::status_change;

impl LocalFd {
    pub fn wait_pidfd(&self) -> Result<WaitStatus, SyscallError> {
        Ok(self.wait_pidfd_rusage()?.0)
    }

    /// Like [`wait_pidfd`], but also returns the reaped child's own CPU times
    /// (the `rusage` out-parameter of `waitid`), for `times` children
    /// accounting.
    pub fn wait_pidfd_rusage(&self) -> Result<(WaitStatus, CpuTimes), SyscallError> {
        // SAFETY: SigInfo is integer types; zeroed is valid.
        let mut info: SigInfo = unsafe { core::mem::zeroed() };
        // SAFETY: `libc::rusage` is all-integer; zeroed is valid.
        let mut raw: libc::rusage = unsafe { core::mem::zeroed() };

        // An interrupted retry: the record handler runs with `sa_flags == 0`
        // (task #582's choice — no `SA_RESTART`), so a handled signal makes the
        // `waitid` answer `EINTR` **after** the handler has flagged it, and the
        // shell's flag-and-keep-walking pattern needs the wait to resume: the
        // pidfd still holds the child (measured, task #585 — a `kill -USR1 $$`
        // command used to abort the shell through this errno).
        loop {
            // SAFETY: SYS_waitid (247) is valid on x86_64 Linux. `self` is a valid
            // pidfd. info and raw are writable memory of the right size for the
            // kernel.
            match cvt(unsafe {
                libc::syscall(
                    libc::SYS_waitid,
                    libc::P_PIDFD as i64,
                    self.as_raw() as i64,
                    &raw mut info,
                    libc::WEXITED as i64,
                    &raw mut raw,
                ) as isize
            }) {
                Ok(_) => break,
                Err(e) => {
                    if matches!(e, SyscallError::Other { errno: EINTR, .. }) {
                        continue;
                    }
                    return Err(e);
                }
            }
        }

        // gamma-equivalent: literal.str_to_empty on `"waitid"` -> `""`; invariant: the error string is only ever rendered on the unreachable arm above
        // #[gamma::skip(literal.str_to_empty, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
        // gamma-equivalent: literal.str_to_xyzzy on `"waitid"` -> `"xyzzy"`; invariant: the error string is only ever rendered on the unreachable arm above
        // #[gamma::skip(literal.str_to_xyzzy, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
        let status = status_change(&info).ok_or(SyscallError::EINVAL("waitid"))?;
        Ok((status, CpuTimes::from_rusage(&raw)))
    }
}
