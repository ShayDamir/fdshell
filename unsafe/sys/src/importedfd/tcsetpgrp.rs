// mutants: --include-test sys --include-test tcsetpgrp

//! `tcsetpgrp(3)` / `tcgetpgrp(3)`: hand the terminal's foreground over to a
//! job's process group, and read whose group has it. The terminal is fd `0`, so
//! both methods take the `ImportedFd` the type rules give the standard streams
//! (STYLE §5.4, §5.8) and the group newtype from [`crate::setpgid`].
//!
//! The kernel answers `EPERM` when the caller is **not** the terminal's
//! foreground process group, and `ENOTTY` when the fd is not a terminal or no
//! session has taken control of one — a fresh `openpty()` pair answers `ENOTTY`
//! for both calls (measured, pinned by `tests/tcsetpgrp.rs`), because nothing
//! owns that pty yet. A shell that is the foreground group of its own terminal —
//! an interactive one, and the only one fdshell gives job control to — is the
//! caller these calls are for.

use crate::setpgid::ProcessGroup;
use crate::{SyscallError, cvt};

impl crate::ImportedFd {
    /// `tcsetpgrp(fd, group)`: make `group` the foreground process group of the
    /// terminal behind `fd`, so it owns the keyboard and may change the terminal's
    /// mode. `EPERM`: the caller is not the current foreground group.
    pub fn tcsetpgrp(&self, group: &ProcessGroup) -> Result<(), SyscallError> {
        // SAFETY: both arguments are values the kernel only reads; every failure is
        // an errno, which `cvt` reports.
        cvt(unsafe { libc::tcsetpgrp(self.as_raw(), group.as_raw()) } as isize).map(|_| ())
    }

    /// `tcgetpgrp(fd)`: the process group currently in the foreground of the
    /// terminal behind `fd`.
    pub fn tcgetpgrp(&self) -> Result<ProcessGroup, SyscallError> {
        // SAFETY: the argument is a value the kernel only reads; every failure is an
        // errno, which `cvt` reports. A -1 return is a failure too, so it is `cvt`
        // that decides, and only a non-negative pgid reaches the newtype.
        let raw = cvt(unsafe { libc::tcgetpgrp(self.as_raw()) } as isize)?;
        Ok(ProcessGroup::from_raw(raw as libc::pid_t))
    }
}
