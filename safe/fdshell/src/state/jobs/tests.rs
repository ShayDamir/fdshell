#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use alloc::vec;

/// A live child (exits 0) as a `Task` — the deque's entries own a real pidfd,
/// so a jobs test forks one and reaps it itself (hermetic: no child outlives
/// the test, LESSONS).
fn child_task() -> Task {
    let (pid, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => sys::exit(0),
        Some(pidfd) => Task {
            pidfd,
            capture_fd: None,
            report_fd: None,
            child_pid: pid,
            captures: Vec::new(),
            cmd: ShortCStr::from(c""),
            launch_seq: 0,
        },
    }
}

/// Reap every task of a drained/depleted table (the tests' teardown: each
/// removal hands back a live child, and every one of them is waited here, so
/// the test leaves no zombie behind).
fn reap(tasks: impl IntoIterator<Item = Task>) {
    for task in tasks {
        let _ = task.pidfd.wait_pidfd_rusage();
    }
}

#[test]
fn push_anon_appends_in_fifo_order() {
    let mut jobs = Jobs::new();
    assert!(jobs.is_empty());
    let first = child_task();
    let second = child_task();
    let (first_pid, second_pid) = (first.child_pid, second.child_pid);
    jobs.push_anon(first);
    jobs.push_anon(second);
    assert_eq!(jobs.anon_len(), 2);
    assert_eq!(jobs.anon_pids(), vec![first_pid, second_pid]);
    assert!(!jobs.is_empty());
    reap(jobs.drain_anon());
    assert!(jobs.is_empty());
}

#[test]
fn remove_by_pid_rotates_the_deque_and_pops_the_job() {
    let mut jobs = Jobs::new();
    let (a, b, c) = (child_task(), child_task(), child_task());
    let (pa, pb, pc) = (a.child_pid, b.child_pid, c.child_pid);
    jobs.push_anon(a);
    jobs.push_anon(b);
    jobs.push_anon(c);
    // The tail job: the two before it rotate to the tail, keeping FIFO order.
    let got = jobs.remove_by_pid(pc).unwrap();
    assert_eq!(got.child_pid, pc);
    assert_eq!(jobs.anon_pids(), vec![pa, pb]);
    reap([got]);
    // The front job: no rotation needed, the deque order is unchanged.
    let got = jobs.remove_by_pid(pa).unwrap();
    assert_eq!(got.child_pid, pa);
    assert_eq!(jobs.anon_pids(), vec![pb]);
    reap([got]);
    let got = jobs.remove_by_pid(pb).unwrap();
    assert_eq!(got.child_pid, pb);
    assert_eq!(jobs.anon_len(), 0);
    reap([got]);
}

#[test]
fn remove_by_pid_prefers_the_named_table() {
    let mut jobs = Jobs::new();
    let task = child_task();
    let pid = task.child_pid;
    let name = ShortCStr::from_vec(b"named".to_vec()).unwrap();
    jobs.insert_named(name.clone(), task);
    let got = jobs.remove_by_pid(pid).unwrap();
    assert_eq!(got.child_pid, pid);
    assert_eq!(jobs.named_len(), 0, "the named entry was the handle");
    assert_eq!(jobs.anon_len(), 0);
    reap([got]);
    assert!(jobs.remove_by_pid(pid).is_none());
}

#[test]
fn named_keys_lists_the_named_table() {
    let mut jobs = Jobs::new();
    let task = child_task();
    let name = ShortCStr::from_vec(b"k1".to_vec()).unwrap();
    jobs.insert_named(name.clone(), task);
    assert_eq!(jobs.named_keys(), vec![name.clone()]);
    assert!(jobs.contains_named(&name));
    reap(jobs.drain_named());
    assert!(!jobs.contains_named(&name));
}

#[test]
fn anon_deque_is_untouched_by_removal_of_a_name() {
    // `unset`/`waitpid &name` only ever touch the named table: a nameless job
    // survives every named removal (`unset` of a name that never held one).
    let mut jobs = Jobs::new();
    let task = child_task();
    let pid = task.child_pid;
    jobs.push_anon(task);
    assert!(
        jobs.remove_named(&ShortCStr::from_vec(b"gone".to_vec()).unwrap())
            .is_none()
    );
    assert_eq!(jobs.anon_len(), 1);
    assert_eq!(jobs.anon_pids(), vec![pid]);
    reap(jobs.drain_anon());
}

/// The launch order is one sequence across **both** tables: `Jobs` stamps it at
/// insert, so the named table's `HashMap` order never leaks into it. The values
/// are exact from a fresh `Jobs::new()`, and a re-insert under an existing name
/// is a new launch — it gets a new number, so the newest launch owns `+`.
#[test]
fn insert_and_push_stamp_a_monotonic_launch_seq_across_both_tables() {
    let mut jobs = Jobs::new();
    let name = ShortCStr::from(c"job");
    let (first, second) = (child_task(), child_task());
    let (pfirst, psecond) = (first.child_pid, second.child_pid);
    jobs.push_anon(first);
    jobs.insert_named(name.clone(), child_task());
    jobs.push_anon(second);
    assert_eq!(jobs.get_named(&name).unwrap().launch_seq, 1);
    let anon: Vec<Task> = jobs.drain_anon().into_iter().collect();
    assert_eq!(
        anon.iter().map(|t| t.launch_seq).collect::<Vec<_>>(),
        vec![0, 2],
        "the deque keeps launch order, so its stamps do too"
    );
    assert_eq!(
        anon.iter().map(|t| t.child_pid).collect::<Vec<_>>(),
        vec![pfirst, psecond]
    );
    reap(anon);
    // The entry about to be replaced is reaped here: the replace drops its
    // pidfd, so the test must have waited for its child already.
    let replaced = jobs.get_named(&name).unwrap();
    let _ = replaced.pidfd.wait_pidfd_rusage();
    jobs.insert_named(name.clone(), child_task());
    assert_eq!(jobs.get_named(&name).unwrap().launch_seq, 3);
    assert_eq!(jobs.named_len(), 1);
    reap(jobs.drain_named());
}

/// Removal from either table leaves every survivor with its own number, so the
/// launch order they spell out is intact — the POSIX `+`/`-` markers the `jobs`
/// builtin prints are the last two of that order, across both tables.
#[test]
fn stamped_order_survives_removal_from_either_table() {
    let mut jobs = Jobs::new();
    let (a, b, c) = (child_task(), child_task(), child_task());
    let (n1, n2, n3) = (child_task(), child_task(), child_task());
    let (pa, pb, pc) = (a.child_pid, b.child_pid, c.child_pid);
    let (pn1, pn3) = (n1.child_pid, n3.child_pid);
    jobs.push_anon(a);
    jobs.insert_named(ShortCStr::from(c"n1"), n1);
    jobs.push_anon(b);
    jobs.insert_named(ShortCStr::from(c"n2"), n2);
    jobs.push_anon(c);
    jobs.insert_named(ShortCStr::from(c"n3"), n3);
    let gone = jobs.remove_named(&ShortCStr::from(c"n2")).unwrap();
    assert_eq!(gone.launch_seq, 3);
    reap([gone]);
    let gone = jobs.remove_by_pid(pb).unwrap();
    assert_eq!(gone.launch_seq, 2);
    reap([gone]);
    let anon = jobs.drain_anon();
    let named = jobs.drain_named();
    let mut order: Vec<(sys::Pid, u64)> = anon
        .iter()
        .chain(named.iter())
        .map(|t| (t.child_pid, t.launch_seq))
        .collect();
    order.sort_by_key(|(_, seq)| *seq);
    assert_eq!(order, vec![(pa, 0), (pn1, 1), (pc, 4), (pn3, 5)]);
    assert_eq!(order.last().unwrap().0, pn3, "the surviving `+` job");
    assert_eq!(order.get(order.len() - 2).unwrap().0, pc, "the `-` job");
    reap(anon);
    reap(named);
}

/// The `cmd` a creation site records is kept byte for byte in either table —
/// nothing here trims or re-quotes it (the named site's text still carries the
/// `&>&name`, the anon site's has already lost its `&`).
#[test]
fn cmd_is_kept_as_the_caller_set_it() {
    let mut jobs = Jobs::new();
    let mut anon = child_task();
    anon.cmd = ShortCStr::from(c"echo a b &");
    let panon = anon.child_pid;
    let mut named = child_task();
    named.cmd = ShortCStr::from(c"echo c &>&job");
    let mut other = child_task();
    other.cmd = ShortCStr::from(c"builtin true &>&job2");
    jobs.push_anon(anon);
    jobs.insert_named(ShortCStr::from(c"job"), named);
    jobs.insert_named(ShortCStr::from(c"job2"), other);
    assert_eq!(jobs.anon_len(), 1);
    assert_eq!(
        jobs.named_len(),
        2,
        "both named jobs are still in the table"
    );
    assert_eq!(
        jobs.get_named(&ShortCStr::from(c"job")).unwrap().cmd,
        ShortCStr::from(c"echo c &>&job")
    );
    assert_eq!(
        jobs.get_named(&ShortCStr::from(c"job2")).unwrap().cmd,
        ShortCStr::from(c"builtin true &>&job2")
    );
    let drained = jobs.drain_anon();
    assert_eq!(drained.front().unwrap().child_pid, panon);
    assert_eq!(drained.front().unwrap().cmd, ShortCStr::from(c"echo a b &"));
    reap(drained);
    reap(jobs.drain_named());
    assert!(jobs.is_empty());
}

/// The pidfd of a row is read from its slot data — the task name of a named job, the child
/// pid of a nameless one — because that is all a snapshot row carries, and the pidfd is the
/// only handle `fg`/`bg` have to signal and wait for the job the resolver picked. A row the
/// tables do not answer is `None`, and the two tables are separate lookups: a pid is never
/// asked of the named table, and a name the table does not hold finds nothing. The name
/// decides a named lookup on its own — the pid beside it is not consulted (a real row's two
/// fields agree; the resolver hands over both).
#[test]
fn a_row_reads_its_own_pidfd_from_its_slot_data() {
    let mut jobs = Jobs::new();
    let name = ShortCStr::from(c"job");
    let (anon, named) = (child_task(), child_task());
    let (anon_pid, named_pid) = (anon.child_pid, named.child_pid);
    // The descriptors the tables are expected to answer, read before the tasks move in (the
    // two children are distinct, so their descriptors are too).
    let (anon_fd, named_fd) = (anon.pidfd.as_raw(), named.pidfd.as_raw());
    jobs.push_anon(anon);
    jobs.insert_named(name.clone(), named);
    assert_eq!(
        jobs.pidfd_of(&None, anon_pid).unwrap().as_raw(),
        anon_fd,
        "the nameless row is found by the pid its slot prints"
    );
    assert_eq!(
        jobs.pidfd_of(&Some(name.clone()), named_pid)
            .unwrap()
            .as_raw(),
        named_fd,
        "the named row is found by the name its slot prints"
    );
    assert_eq!(
        jobs.pidfd_of(&Some(name.clone()), anon_pid)
            .unwrap()
            .as_raw(),
        named_fd,
        "the name decides a named lookup on its own"
    );
    assert!(
        jobs.pidfd_of(&None, named_pid).is_none(),
        "a named job is not in the table a pid is looked up in"
    );
    assert!(
        jobs.pidfd_of(&Some(ShortCStr::from(c"other")), anon_pid)
            .is_none(),
        "a name the table does not hold answers nothing"
    );
    assert!(
        jobs.pidfd_of(&None, sys::Pid::from_raw(0)).is_none(),
        "a pid that is no job's slot came from elsewhere"
    );
    reap(jobs.drain_anon());
    reap(jobs.drain_named());
}

/// The inserters hand back the stamp they gave at insert (task #695's launch line prints
/// it): one sequence across both tables, so the returned number is the job's number and
/// never a re-read of the counter.
#[test]
fn the_inserters_return_the_stamp_they_gave() {
    let mut jobs = Jobs::new();
    let name = ShortCStr::from(c"job");
    assert_eq!(jobs.push_anon(child_task()), 0);
    assert_eq!(jobs.insert_named(name.clone(), child_task()), 1);
    assert_eq!(jobs.push_anon(child_task()), 2);
    assert_eq!(jobs.get_named(&name).unwrap().launch_seq, 1);
    let anon: Vec<Task> = jobs.drain_anon().into_iter().collect();
    assert_eq!(
        anon.iter().map(|task| task.launch_seq).collect::<Vec<_>>(),
        vec![0, 2],
        "the stored stamp and the returned one agree"
    );
    reap(anon);
    let named = jobs.drain_named();
    reap(named);
}

/// Re-inserting a name under a new pid invalidates the old pid's lookup:
/// the old task is replaced (its pidfd drops), so `remove_by_pid` with the
/// old pid must miss, and only the new pid resolves.
#[test]
fn reinserting_a_name_invalidates_the_old_pid_lookup() {
    let mut jobs = Jobs::new();
    let name = ShortCStr::from(c"job");
    let (old, new) = (child_task(), child_task());
    let (pold, pnew) = (old.child_pid, new.child_pid);
    jobs.insert_named(name.clone(), old);
    // The entry about to be replaced is reaped here: the replace drops its
    // pidfd, so the test must have waited for its child already.
    let _ = jobs.get_named(&name).unwrap().pidfd.wait_pidfd_rusage();
    jobs.insert_named(name.clone(), new);
    assert!(jobs.remove_by_pid(pold).is_none());
    let got = jobs.remove_by_pid(pnew).unwrap();
    assert_eq!(got.child_pid, pnew);
    assert_eq!(jobs.named_len(), 0);
    reap([got]);
}

/// `remove_named` invalidates the pid lookup for the removed task.
#[test]
fn remove_named_invalidates_the_pid_lookup() {
    let mut jobs = Jobs::new();
    let name = ShortCStr::from(c"job");
    let task = child_task();
    let pid = task.child_pid;
    jobs.insert_named(name.clone(), task);
    let got = jobs.remove_named(&name).unwrap();
    reap([got]);
    assert!(jobs.remove_by_pid(pid).is_none());
}

/// `drain_named` clears the pid index: every drained pid misses afterwards.
#[test]
fn drain_named_clears_the_pid_index() {
    let mut jobs = Jobs::new();
    let (a, b) = (child_task(), child_task());
    let (pa, pb) = (a.child_pid, b.child_pid);
    jobs.insert_named(ShortCStr::from(c"a"), a);
    jobs.insert_named(ShortCStr::from(c"b"), b);
    reap(jobs.drain_named());
    assert!(jobs.remove_by_pid(pa).is_none());
    assert!(jobs.remove_by_pid(pb).is_none());
}

/// Removing a middle anon job preserves FIFO order and `anon_len` of the
/// rest; a second removal of the same pid misses.
#[test]
fn removing_a_middle_anon_job_preserves_fifo_order() {
    let mut jobs = Jobs::new();
    let (a, b, c) = (child_task(), child_task(), child_task());
    let (pa, pb, pc) = (a.child_pid, b.child_pid, c.child_pid);
    jobs.push_anon(a);
    jobs.push_anon(b);
    jobs.push_anon(c);
    let got = jobs.remove_by_pid(pb).unwrap();
    assert_eq!(got.child_pid, pb);
    assert_eq!(jobs.anon_len(), 2);
    assert_eq!(jobs.anon_pids(), vec![pa, pc]);
    reap([got]);
    assert!(jobs.remove_by_pid(pb).is_none());
    reap(jobs.drain_anon());
    assert_eq!(jobs.anon_len(), 0);
}

/// A `remove_named` that leaves a stale pid entry would let a later
/// `remove_by_pid` for the old pid delete the *new* job under the name.
#[test]
fn remove_named_then_reinsert_keeps_the_new_job() {
    let mut jobs = Jobs::new();
    let name = ShortCStr::from(c"job");
    let (old, new) = (child_task(), child_task());
    let (pold, pnew) = (old.child_pid, new.child_pid);
    jobs.insert_named(name.clone(), old);
    let _ = jobs.remove_named(&name).unwrap().pidfd.wait_pidfd_rusage();
    jobs.insert_named(name.clone(), new);
    assert!(jobs.remove_by_pid(pold).is_none());
    assert!(jobs.get_named(&name).is_some());
    let got = jobs.remove_by_pid(pnew).unwrap();
    assert_eq!(got.child_pid, pnew);
    reap([got]);
}

/// Same stale-entry shape through `remove_by_pid` itself: after removing by
/// pid and re-inserting the name, the old pid must not resolve again.
#[test]
fn remove_by_pid_then_reinsert_keeps_the_new_job() {
    let mut jobs = Jobs::new();
    let name = ShortCStr::from(c"job");
    let (old, new) = (child_task(), child_task());
    let (pold, pnew) = (old.child_pid, new.child_pid);
    jobs.insert_named(name.clone(), old);
    let _ = jobs.remove_by_pid(pold).unwrap().pidfd.wait_pidfd_rusage();
    jobs.insert_named(name.clone(), new);
    assert!(jobs.remove_by_pid(pold).is_none());
    assert!(jobs.get_named(&name).is_some());
    let got = jobs.remove_by_pid(pnew).unwrap();
    assert_eq!(got.child_pid, pnew);
    reap([got]);
}

/// Same stale-entry shape through `drain_named`.
#[test]
fn drain_named_then_reinsert_keeps_the_new_job() {
    let mut jobs = Jobs::new();
    let name = ShortCStr::from(c"job");
    let (old, new) = (child_task(), child_task());
    let (pold, pnew) = (old.child_pid, new.child_pid);
    jobs.insert_named(name.clone(), old);
    reap(jobs.drain_named());
    jobs.insert_named(name.clone(), new);
    assert!(jobs.remove_by_pid(pold).is_none());
    assert!(jobs.get_named(&name).is_some());
    let got = jobs.remove_by_pid(pnew).unwrap();
    assert_eq!(got.child_pid, pnew);
    reap([got]);
}

/// `drain` clears the pid index: a drained pid must not tombstone a job
/// pushed after the drain (positions restart at 0).
#[test]
fn anon_remove_by_pid_after_drain_misses_the_drained_pid() {
    let mut jobs = Jobs::new();
    let (old, new) = (child_task(), child_task());
    let (pold, pnew) = (old.child_pid, new.child_pid);
    jobs.push_anon(old);
    reap(jobs.drain_anon());
    jobs.push_anon(new);
    assert!(jobs.remove_by_pid(pold).is_none());
    assert_eq!(jobs.anon_pids(), vec![pnew]);
    reap(jobs.drain_anon());
}

/// `is_empty` answers false when either table holds a job.
#[test]
fn is_empty_is_false_with_only_a_named_job() {
    let mut jobs = Jobs::new();
    jobs.insert_named(ShortCStr::from(c"job"), child_task());
    assert!(!jobs.is_empty());
    reap(jobs.drain_named());
    assert!(jobs.is_empty());
}

/// `total` counts both tables together — the live count the `set --max-jobs`
/// cap gates on — and drops as either table is reaped away.
#[test]
fn total_counts_both_tables_and_drops_on_removal() {
    let mut jobs = Jobs::new();
    assert_eq!(jobs.total(), 0);
    let (a, b) = (child_task(), child_task());
    let pa = a.child_pid;
    jobs.push_anon(a);
    jobs.insert_named(ShortCStr::from(c"job"), b);
    assert_eq!(jobs.total(), 2);
    reap(jobs.remove_by_pid(pa));
    assert_eq!(jobs.total(), 1);
    reap(jobs.remove_named(&ShortCStr::from(c"job")));
    assert_eq!(jobs.total(), 0);
}
