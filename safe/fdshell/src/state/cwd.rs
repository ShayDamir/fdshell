// mutants: -C --lib -C --test -C strict -- -E 'test(/^state::/) | binary(strict)'

use sys::LocalFd;
use sys::ShortCStr;

use super::ShellState;

impl ShellState {
    /// The shell's pinned `%CWD` directory fd — the default strict resolution
    /// base for redirect targets and the PATH search (it follows `cd`).
    /// `None` only before startup seeds it (defensive: callers fall back to
    /// the process CWD).
    pub(crate) fn cwd_fd(&self) -> Option<&LocalFd> {
        self.fds.get::<ShortCStr>(&c"CWD".into()).map(|v| &v.fd)
    }

    /// The strict resolution base: the user's pin (`strict_dirfd`, frozen by
    /// `shopt -s strict --dirfd %X` — a clone `cd` cannot move) when set,
    /// else [`ShellState::cwd_fd`]. The seven resolution sites read this one;
    /// the env hand-off and `%CWD` itself keep [`ShellState::cwd_fd`].
    pub(crate) fn strict_base_fd(&self) -> Option<&LocalFd> {
        match &self.strict_dirfd {
            Some(fd) => Some(fd),
            None => self.cwd_fd(),
        }
    }
}
