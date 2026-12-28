//! The pipes a **parent-side** process substitution leaves in the shell: the
//! surfaces that expand a word in the shell itself (`:`, `cd`, `eval`, `source`,
//! `read`, `set`, `trap`, `hash`, `local`/`let`, assignments, `case`, a
//! function-call word) never fork, so no export `dup` qualifies (STYLE §5.11)
//! and the rendered path names the shell's own `CLOEXEC` descriptor. It must
//! stay open while the command that used the path runs, and the command's
//! boundary — the one that restores the redirect scope — closes it. That is why
//! `x=<(echo hi); cat "$x"` fails in bash too: the fd died with the command that
//! created it.
//!
//! The body forked in the shell itself also leaves its **pidfd** here: the
//! body is the shell's own child, and dropping the pidfd would leave it a
//! zombie forever — the shell never waits for a body, but it reaps one
//! non-blockingly at the command boundary, so a finished body is collected
//! and a still-running one is retained for the next boundary.

// mutants: --include-test fdshell --include-test procsub

use alloc::vec::Vec;

use sys::LocalFd;
use sys::getrusage::CpuTimes;

use super::ShellState;

/// The kept pipe ends and body pidfds, one entry per substitution the shell
/// performed.
#[derive(Default)]
pub(crate) struct ProcSubst {
    kept: Vec<LocalFd>,
    bodies: Vec<LocalFd>,
}

impl ProcSubst {
    /// Take ownership of `fd` and its body's `pidfd` for the duration of the
    /// command; the number of `fd` is the one the rendered path names.
    pub(crate) fn keep(&mut self, fd: LocalFd, pidfd: LocalFd) {
        self.kept.push(fd);
        self.bodies.push(pidfd);
    }

    /// Close every kept end: the command that could use the paths has finished,
    /// and bash's fds die with it. Also reaps, non-blockingly, every body that
    /// has already exited, returning the reaped bodies' CPU times (the
    /// boundary accrues them; the body's status is discarded — bash's
    /// `cat <(exit 7); echo $?` is `0`). Still-running bodies are retained
    /// for the next boundary: unlike the pipe ends, a pidfd that polls
    /// `None` must not be dropped.
    pub(crate) fn drain(&mut self) -> Vec<CpuTimes> {
        self.kept.clear();
        self.reap_bodies()
    }

    /// Poll each kept body pidfd once, non-blockingly: reaped bodies drop
    /// and their CPU times are returned, still-running bodies are retained,
    /// and a body already reaped elsewhere answers `ECHILD` and drops too.
    /// Any other error retains the pidfd — the sweep must never abort the
    /// shell, and a transient error is retried at the next boundary. The
    /// kept pipe ends are untouched here: only [`drain`] closes them.
    pub(crate) fn reap_bodies(&mut self) -> Vec<CpuTimes> {
        let mut reaped = Vec::new();
        let mut retained = Vec::new();
        for pidfd in core::mem::take(&mut self.bodies) {
            match pidfd.poll_exit() {
                Ok(Some((_, times))) => reaped.push(times),
                Ok(None) => retained.push(pidfd),
                Err(e) if e.errno() == sys::errno::ECHILD => {}
                Err(_) => retained.push(pidfd),
            }
        }
        self.bodies = retained;
        reaped
    }
}

impl ShellState {
    /// Reap, non-blockingly, the process-substitution bodies forked in this
    /// process, accruing their CPU times. A forked child inherits a copy of
    /// the pidfd list, but its bodies are not its children — the `in_shell`
    /// gate (as in `substitute/proc_subst.rs::in_shell`) keeps a stage or
    /// subshell from polling the parent's bodies.
    pub(crate) fn reap_procsub_bodies(&mut self) {
        if self.shell_pid == sys::env::getpid() {
            for times in self.procsub.reap_bodies() {
                self.add_child_times(times);
            }
        }
    }
}

#[cfg(test)]
mod tests;
