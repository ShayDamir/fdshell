use super::Jobs;
use crate::task::Task;
use alloc::vec::Vec;
use sys::ShortCStr;

impl Jobs {
    /// Insert (replacing) a named pidvar job under `name`, stamping its launch number
    /// (a re-insert is a new launch, so it gets a new number) and handing that number
    /// back: the launch line prints it (task #695).
    pub(crate) fn insert_named(&mut self, name: ShortCStr, mut task: Task) -> u64 {
        let seq = self.stamp(&mut task);
        if let Some(pid) = self.named.get(&name).map(|t| t.child_pid) {
            self.evict(&pid, &name);
        }
        let pid = task.child_pid;
        self.named.insert(name.clone(), task);
        self.named_by_pid.insert(pid, name);
        seq
    }

    /// Remove a named job by name (`unset`, `waitpid &name`).
    pub(crate) fn remove_named(&mut self, name: &ShortCStr) -> Option<Task> {
        let task = self.named.remove(name)?;
        self.evict(&task.child_pid, name);
        Some(task)
    }

    /// The named job stored under `name` (`wait { &task }` arms poll its pidfd).
    pub(crate) fn get_named(&self, name: &ShortCStr) -> Option<&Task> {
        self.named.get(name)
    }

    /// `true` when the named table holds `name`.
    pub(crate) fn contains_named(&self, name: &ShortCStr) -> bool {
        self.named.contains_key(name)
    }

    /// The named table's job count.
    pub(crate) fn named_len(&self) -> usize {
        self.named.len()
    }

    /// The named table's keys, in iteration order (`wait` without operands).
    pub(crate) fn named_keys(&self) -> Vec<ShortCStr> {
        self.named.keys().cloned().collect()
    }

    /// Drain the named table (every job, in iteration order).
    pub(crate) fn drain_named(&mut self) -> Vec<Task> {
        let mut out = Vec::new();
        for (name, task) in core::mem::take(&mut self.named) {
            self.evict(&task.child_pid, &name);
            out.push(task);
        }
        out
    }
}
