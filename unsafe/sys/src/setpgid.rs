// mutants: -C --lib -C --test -C setpgid -- -E 'binary(setpgid)'

//! `setpgid(2)` — the only place in the tree that names a process-group id, so
//! the newtype lives here with the raw pid it wraps (STYLE §5.1).
//!
//! A job owns exactly one process group, and the group's id is the pid of the
//! job's **first** process; every later member of the job is moved into that
//! id. The parent makes the call after the fork — a child-side call races the
//! child's own `exec()`, which is why the shape here is parent-side (bash's
//! `make_child_pgrp` runs in the parent for the same reason).

use crate::{Pid, SyscallError, cvt};

/// A process-group id: what `setpgid` moves a process into, and what
/// `tcsetpgrp` hands a terminal over to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessGroup(libc::pid_t);

impl ProcessGroup {
    /// The group a job owns — its id is the pid of the job's first process, so
    /// a one-member job's group id equals that process's pid.
    pub fn from_leader(leader: &Pid) -> Self {
        Self(leader.as_raw())
    }

    /// The group the calling process belongs to (`getpgrp(2)`): the group the
    /// shell hands the terminal back to after a job's run.
    pub fn of_self() -> Result<Self, SyscallError> {
        // SAFETY: `getpgrp()` takes no arguments; the calling process is always
        // a member of a process group, so it never answers the -1 `cvt` reads as
        // a failure.
        cvt(unsafe { libc::getpgrp() } as isize).map(|raw| Self(raw as libc::pid_t))
    }

    /// A group read back from the kernel (`tcgetpgrp`), its raw id.
    pub const fn from_raw(raw: libc::pid_t) -> Self {
        Self(raw)
    }

    pub const fn as_raw(self) -> libc::pid_t {
        self.0
    }
}

/// `setpgid(pid, pgid)`: put `pid`'s process into the group `pgid`. `pid` is the
/// caller or one of its children, and `pgid` is a group the caller may reach —
/// its own, or one its child can join. An unreachable group answers `EPERM`; a
/// pid that is not the caller's child answers `ESRCH`.
pub fn setpgid(pid: &Pid, group: &ProcessGroup) -> Result<(), SyscallError> {
    // SAFETY: both arguments are plain integers the kernel only reads; every
    // failure is an errno, which `cvt` reports.
    cvt(unsafe { libc::setpgid(pid.as_raw(), group.as_raw()) } as isize).map(|_| ())
}
