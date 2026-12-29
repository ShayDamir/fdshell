// mutants: --include-test fdshell --include-test wait --include-test unset
//! The nameless (`&`) job deque, indexed by child pid (task #840).
//!
//! Removal tombstones the deque slot (`Option<Task>`), so positions never
//! shift and `by_pid` stays valid: `remove_by_pid` is O(1) instead of a
//! scan plus a rotate. A tombstoned task is dropped exactly once — on the
//! `take` in `remove_by_pid`, on compaction in `drain`, or on `Anon` drop.

use crate::task::Task;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use hashbrown::HashMap;

/// The nameless deque: FIFO `Task`s in `slots`, with live slots counted in
/// `live` and indexed by child pid in `by_pid`.
pub(crate) struct Anon {
    slots: VecDeque<Option<Task>>,
    by_pid: HashMap<sys::Pid, usize>,
    live: usize,
}

impl Anon {
    pub(crate) fn new() -> Self {
        Self {
            slots: VecDeque::new(),
            by_pid: HashMap::new(),
            live: 0,
        }
    }

    /// Record a job at the tail of the deque.
    pub(crate) fn push(&mut self, task: Task) {
        let pos = self.slots.len();
        self.by_pid.insert(task.child_pid, pos);
        self.slots.push_back(Some(task));
        self.live += 1;
    }

    /// The number of live jobs in the deque.
    pub(crate) fn len(&self) -> usize {
        self.live
    }

    /// `true` when the deque holds no live job.
    pub(crate) fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// The live jobs' child pids, in FIFO order.
    pub(crate) fn pids(&self) -> Vec<sys::Pid> {
        self.slots
            .iter()
            .filter_map(|task| task.as_ref().map(|t| t.child_pid))
            .collect()
    }

    /// The live jobs as (child pid, pidfd) pairs, FIFO order.
    pub(crate) fn pidfds(&self) -> Vec<(sys::Pid, &sys::LocalFd)> {
        self.slots
            .iter()
            .filter_map(|task| task.as_ref().map(|t| (t.child_pid, &t.pidfd)))
            .collect()
    }

    /// Remove the live job with `pid`, tombstoning its slot.
    pub(crate) fn remove_by_pid(&mut self, pid: sys::Pid) -> Option<Task> {
        let at = *self.by_pid.get(&pid)?;
        // gamma-equivalent: stmt.delete_call on `self.by_pid.remove(&pid)` -> ``; invariant: a stale entry is harmless: the tombstoned slot's take() returns None, so a repeat removal still misses and drain clears the index; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(stmt.delete_call, reason = "a stale entry is harmless: the tombstoned slot's take() returns None, so a repeat removal still misses and drain clears the index", tag = "equivalent")]
        self.by_pid.remove(&pid);
        let taken = self.slots.get_mut(at)?.take();
        // gamma-equivalent: cond.always_true on `taken.is_some()` -> `true`; invariant: by_pid records only live slots, so take() always yields Some and the decrement always runs; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(cond.always_true, reason = "by_pid records only live slots, so take() always yields Some and the decrement always runs", tag = "equivalent")]
        if taken.is_some() {
            self.live -= 1;
        }
        taken
    }

    /// Drain the live jobs in FIFO order, dropping tombstones.
    pub(crate) fn drain(&mut self) -> VecDeque<Task> {
        let drained: VecDeque<Option<Task>> = core::mem::take(&mut self.slots);
        self.by_pid.clear();
        self.live = 0;
        drained.into_iter().flatten().collect()
    }

    /// The live jobs in FIFO order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Task> {
        self.slots.iter().filter_map(|task| task.as_ref())
    }

    /// The live job with `pid`, if any.
    pub(crate) fn find_by_pid(&self, pid: sys::Pid) -> Option<&Task> {
        let at = *self.by_pid.get(&pid)?;
        self.slots.get(at)?.as_ref()
    }
}
