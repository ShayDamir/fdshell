//! Lazy, once-per-session launch of a companion over a socketpair.
//!
//! The first completion use forks the companion once (the fork window
//! is [`spawn`]'s) and hands it fresh non-CLOEXEC dups of the
//! socketpair end and of the pinned cwd dirfd, rendered as env-var
//! numbers (the `FDSHELL_SOCKET` pattern, STYLE §5.6). Later uses
//! reuse the one running companion. A launch failure is terminal for
//! the session — no retry storm — and degrades to "no candidates",
//! never a fatal error. `shutdown()` drops the shell end so the
//! companion sees EOF, then reaps it via the pidfd: single-threaded,
//! no watcher, no background reaper.

mod spawn;

use core::cell::{RefCell, RefMut};

use sys::{LocalFd, ShortCStr};

use super::Companion;

pub(crate) struct CompanionHandle(RefCell<Launch>);

impl CompanionHandle {
    pub(crate) fn new() -> Self {
        Self(RefCell::new(Launch::new()))
    }

    pub(crate) fn launch(&self) -> RefMut<'_, Launch> {
        self.0.borrow_mut()
    }

    pub(crate) fn shutdown(&self) {
        self.launch().shutdown();
    }
}

pub(crate) struct Launch {
    state: State,
}

enum State {
    Untried,
    Running {
        client: Companion,
        pidfd: LocalFd,
    },
    /// A launch was attempted and failed: terminal for the session.
    Failed,
    /// Shut down; the pidfd is kept so callers can confirm the reap.
    Shutdown {
        pidfd: LocalFd,
    },
}

impl Launch {
    pub(crate) fn new() -> Self {
        Self {
            state: State::Untried,
        }
    }

    /// The running client, launching on first use. `command` and `cwd` are
    /// consulted only while `Untried`; once a launch is attempted the
    /// snapshot is taken and later values are ignored.
    pub(crate) fn ensure(
        &mut self,
        command: Option<&ShortCStr>,
        cwd: Option<&LocalFd>,
    ) -> Option<&Companion> {
        if matches!(self.state, State::Untried) {
            self.attempt(command, cwd);
        }
        match &self.state {
            State::Running { client, .. } => Some(client),
            _ => None,
        }
    }

    fn attempt(&mut self, command: Option<&ShortCStr>, cwd: Option<&LocalFd>) {
        let (Some(command), Some(cwd)) = (command, cwd) else {
            // No command configured: today's behaviour, and not a launch
            // attempt — a later prompt may set the variable. A command
            // without a pinned dirfd cannot launch: terminal.
            if command.is_some() {
                self.state = State::Failed;
            }
            return;
        };
        if command.is_empty() {
            return;
        }
        self.state = match spawn::spawn(command, cwd) {
            Ok(running) => State::Running {
                client: running.0,
                pidfd: running.1,
            },
            Err(()) => State::Failed,
        };
    }

    /// Close the shell end so the companion sees EOF, then reap it: a
    /// `poll_exit` first, and only a still-running companion gets
    /// `SIGTERM` and a blocking wait. Every error is swallowed — shell
    /// exit must never fail because of the companion.
    pub(crate) fn shutdown(&mut self) {
        match core::mem::replace(&mut self.state, State::Failed) {
            State::Running { client, pidfd } => {
                drop(client);
                if pidfd.poll_exit().is_ok_and(|pending| pending.is_none()) {
                    let _ = pidfd.send_signal(sys::signal::SIGTERM);
                    let _ = pidfd.wait_stop_or_exit();
                }
                self.state = State::Shutdown { pidfd };
            }
            other => self.state = other,
        }
    }
}

#[cfg(test)]
mod tests;
