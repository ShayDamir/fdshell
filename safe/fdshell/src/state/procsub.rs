//! The pipes a **parent-side** process substitution leaves in the shell: the
//! surfaces that expand a word in the shell itself (`:`, `cd`, `eval`, `source`,
//! `read`, `set`, `trap`, `hash`, `local`/`let`, assignments, `case`, a
//! function-call word) never fork, so no export `dup` qualifies (STYLE §5.11)
//! and the rendered path names the shell's own `CLOEXEC` descriptor. It must
//! stay open while the command that used the path runs, and the command's
//! boundary — the one that restores the redirect scope — closes it. That is why
//! `x=<(echo hi); cat "$x"` fails in bash too: the fd died with the command that
//! created it.

use alloc::vec::Vec;
use sys::LocalFd;

/// The kept pipe ends, one entry per substitution the shell performed.
pub(crate) struct ProcSubst {
    kept: Vec<LocalFd>,
}

impl ProcSubst {
    /// A fresh owner with nothing kept.
    pub(crate) fn new() -> Self {
        Self { kept: Vec::new() }
    }

    /// Take ownership of `fd` for the duration of the command; its number is the
    /// one the rendered path names.
    pub(crate) fn keep(&mut self, fd: LocalFd) {
        self.kept.push(fd);
    }

    /// Close every kept end: the command that could use the paths has finished,
    /// and bash's fds die with it.
    pub(crate) fn drain(&mut self) {
        self.kept.clear();
    }
}

impl Default for ProcSubst {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
