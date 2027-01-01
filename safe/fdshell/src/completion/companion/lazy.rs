//! The lazy provider: a `Provider` that launches the companion on its
//! first `candidates()` call and delegates to the running client after
//! that. Built per prompt from the shell's current `FDSHELL_COMPANION`
//! and a clone of the pinned cwd fd; the launch itself is taken once,
//! inside [`super::Launch::ensure`], so a later prompt's snapshot never
//! relaunches. Unset command or failed launch answers `[]` — the seam's
//! "no candidates", never an error.

use alloc::rc::Rc;
use alloc::vec::Vec;

use sys::{LocalFd, ShortCStr};

use super::CompanionHandle;
use crate::completion::Provider;

pub(crate) struct LazyCompanion {
    handle: Rc<CompanionHandle>,
    command: Option<ShortCStr>,
    cwd: Option<LocalFd>,
}

impl LazyCompanion {
    pub(crate) fn new(
        handle: Rc<CompanionHandle>,
        command: Option<ShortCStr>,
        cwd: Option<LocalFd>,
    ) -> Self {
        Self {
            handle,
            command,
            cwd,
        }
    }
}

impl Provider for LazyCompanion {
    fn candidates(&self, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        let mut launch = self.handle.launch();
        let Some(client) = launch.ensure(self.command.as_ref(), self.cwd.as_ref()) else {
            return Vec::new();
        };
        client.candidates(buffer, cursor, word)
    }
}

#[cfg(test)]
mod tests;
