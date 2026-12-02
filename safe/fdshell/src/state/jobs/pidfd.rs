// mutants: -C --lib -C --test -C wait -C --test -C unset -- -E 'test(/^state::jobs::/) | binary(wait) | binary(unset)'

//! The pidfd of one job (task #18, STYLE §2.6 extraction from `jobs.rs`): the handle
//! `fg`/`bg` signal and wait for, read from the slot data a snapshot row carries — the task
//! name of a named job, the child pid of a nameless one (`fg`/`bg` act on the job the
//! resolver picked, and the pidfd is the only handle to it). The tables own every pidfd, so
//! this is the only route from a resolved row to the job it picked.

use super::Jobs;
use sys::ShortCStr;

impl Jobs {
    /// The pidfd of the row whose slot data is `name` (a named job's task name) and `pid`
    /// (a nameless job's slot). `None` means the row did not come from these tables.
    pub(crate) fn pidfd_of(
        &self,
        name: &Option<ShortCStr>,
        pid: sys::Pid,
    ) -> Option<&sys::LocalFd> {
        let task = match name {
            Some(name) => self.named.get(name),
            None => self.anon.iter().find(|task| task.child_pid == pid),
        };
        Some(&task?.pidfd)
    }
}
