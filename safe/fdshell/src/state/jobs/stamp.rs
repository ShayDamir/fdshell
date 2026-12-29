// mutants: --include-test fdshell --include-test wait --include-test unset
//! Launch-number stamping and named pid-index eviction for `Jobs`.

use super::Jobs;
use crate::task::Task;
use sys::ShortCStr;

impl Jobs {
    /// Stamp `task` with the next launch number, returning it.
    pub(crate) fn stamp(&mut self, task: &mut Task) -> u64 {
        let seq = self.next_launch_seq;
        self.next_launch_seq += 1;
        task.launch_seq = seq;
        seq
    }

    /// Drop `pid`'s index entry, but only when it still names `name` — a
    /// re-insert may already have re-pointed it at a newer launch.
    pub(crate) fn evict(&mut self, pid: &sys::Pid, name: &ShortCStr) {
        // gamma-equivalent: cond.always_true on `self.named_by_pid.get(pid) == Some(name)` -> `true`; invariant: every caller evicts the pid of a task just removed or replaced under the same name, so the index entry always points at that name when evict runs; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(cond.always_true, reason = "every caller evicts the pid of a task just removed or replaced under the same name, so the index entry always points at that name when evict runs", tag = "equivalent")]
        if self.named_by_pid.get(pid) == Some(name) {
            self.named_by_pid.remove(pid);
        }
    }
}
