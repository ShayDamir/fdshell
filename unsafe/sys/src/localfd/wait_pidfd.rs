// mutants: --include-test kill --include-test pidfd_send_signal --include-test sigaction

mod wait_nowait;

use crate::getrusage::CpuTimes;
use crate::siginfo::{SigInfo, WaitStatus};
use crate::{LocalFd, SyscallError, cvt};
use libc::EINTR;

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

        // gamma-equivalent: literal.str_to_empty on `"waitid"` -> `""`; invariant: the error string is only ever rendered on the unreachable arm above; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.str_to_empty, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
        // gamma-equivalent: literal.str_to_xyzzy on `"waitid"` -> `"xyzzy"`; invariant: the error string is only ever rendered on the unreachable arm above; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.str_to_xyzzy, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
        let status = status_change(&info).ok_or(SyscallError::EINVAL("waitid"))?;
        Ok((status, CpuTimes::from_rusage(&raw)))
    }

    /// `waitid(WEXITED + WUNTRACED)`: block until the pidfd's process exits **or
    /// stops**. The stop is the point of this variant: a shell with job control
    /// must be woken when its foreground job is stopped, the way bash's
    /// `SIGCHLD` handler wakes it.
    pub fn wait_stop_or_exit(&self) -> Result<WaitStatus, SyscallError> {
        Ok(self.wait_stop_or_exit_rusage()?.0)
    }

    /// The blocking stop-or-exit wait, also giving back the child's CPU times — a
    /// shell with job control waits here instead of at [`wait_pidfd_rusage`], and its
    /// children accounting must keep working through a stop. On a **stop** the times
    /// are the child's usage *so far* (it is still running, somewhere); on an exit they
    /// are its total. Pinned by `tests/kill.rs`.
    pub fn wait_stop_or_exit_rusage(&self) -> Result<(WaitStatus, CpuTimes), SyscallError> {
        // SAFETY: `libc::rusage` is all-integer; zeroed is valid.
        let mut raw: libc::rusage = unsafe { core::mem::zeroed() };
        // A blocking `waitid` never answers without a report, so the `None` here
        // is the impossible-state path (STYLE §4.10, the arm above).
        // gamma-equivalent: literal.str_to_empty on `"waitid"` -> `""`; invariant: the error string is only ever rendered on the unreachable arm above; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.str_to_empty, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
        // gamma-equivalent: literal.str_to_xyzzy on `"waitid"` -> `"xyzzy"`; invariant: the error string is only ever rendered on the unreachable arm above; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.str_to_xyzzy, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
        let info = self
            .waitid_change(libc::WEXITED + libc::WUNTRACED, Some(&mut raw))?
            .ok_or(SyscallError::EINVAL("waitid"))?;
        // gamma-equivalent: literal.str_to_empty on `"waitid"` -> `""`; invariant: the error string is only ever rendered on the unreachable arm above; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.str_to_empty, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
        // gamma-equivalent: literal.str_to_xyzzy on `"waitid"` -> `"xyzzy"`; invariant: the error string is only ever rendered on the unreachable arm above; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.str_to_xyzzy, reason = "the error string is only ever rendered on the unreachable arm above", tag = "equivalent")]
        let status = status_change(&info).ok_or(SyscallError::EINVAL("waitid"))?;
        Ok((status, CpuTimes::from_rusage(&raw)))
    }

    /// `waitid(WEXITED + WUNTRACED + WNOHANG)`: report a state change *if one is
    /// pending* — an exit, a death by signal, or a stop — and `Ok(None)` when
    /// nothing has changed. A pending report is **consumed** by reading it (the
    /// kernel reports each change once), so a caller that answers a question with
    /// this call has to remember the answer.
    pub fn poll_stop_or_exit(&self) -> Result<Option<WaitStatus>, SyscallError> {
        let pending = self.waitid_change(libc::WEXITED + libc::WUNTRACED + libc::WNOHANG, None)?;
        Ok(pending.as_ref().and_then(status_change))
    }

    /// The call both stop-aware waits make: the flags differ, the `EINTR` retry is
    /// the existing rule (a handled signal answers `EINTR` after the handler has
    /// flagged it, so the wait resumes — task #585), and a success with an empty
    /// `si_code` is the `WNOHANG` no-change answer. `rusage` is the out-parameter the
    /// rusage variant wants; `None` passes `NULL`.
    fn waitid_change(
        &self,
        options: libc::c_int,
        mut rusage: Option<&mut libc::rusage>,
    ) -> Result<Option<SigInfo>, SyscallError> {
        // SAFETY: SigInfo is integer types; zeroed is valid.
        let mut info: SigInfo = unsafe { core::mem::zeroed() };
        loop {
            // SAFETY: SYS_waitid (247) is valid on x86_64 Linux; `self` is a valid
            // pidfd, `&raw mut info` is writable memory of the right size for the
            // kernel, and `rusage` is either `None` (the kernel accepts `NULL`) or
            // writable memory of the right size for the kernel.
            match cvt(unsafe {
                libc::syscall(
                    libc::SYS_waitid,
                    libc::P_PIDFD as i64,
                    self.as_raw() as i64,
                    &raw mut info,
                    options as i64,
                    match rusage.as_mut() {
                        Some(raw) => *raw as *mut libc::rusage,
                        None => core::ptr::null_mut(),
                    },
                ) as isize
            }) {
                Ok(_) => break,
                Err(SyscallError::Other { errno, .. }) if errno == libc::EINTR => continue,
                Err(e) => return Err(e),
            }
        }
        if info.si_code == 0 {
            return Ok(None);
        }
        Ok(Some(info))
    }
}

/// The `si_code` of a state change, read as a status: an exit, a death by signal,
/// or a **stop**, whose payload is the stopping signal. Anything else — the empty
/// `si_code` of a `WNOHANG` call that found nothing — is `None`.
fn status_change(info: &SigInfo) -> Option<WaitStatus> {
    match info.si_code {
        libc::CLD_EXITED => Some(WaitStatus::Exited(info.si_status)),
        libc::CLD_KILLED | libc::CLD_DUMPED => Some(WaitStatus::Signaled(info.si_status)),
        libc::CLD_STOPPED => Some(WaitStatus::Stopped(info.si_status)),
        _ => None,
    }
}
