// mutants: --include-test fdshell --include-test wait --include-test trap
//! The types of one poll round: what a polled fd is released as, the
//! descriptors to poll, and the round's `after` arms and deadline.

use alloc::vec::Vec;

use sys::ShortCStr;

/// What to release (close) a polled fd as when its arm does not keep it.
#[derive(Clone)]
pub(crate) enum ReleaseKey {
    None,
    Var(ShortCStr),
    Array {
        arr: ShortCStr,
        source: ShortCStr,
    },
    Task(ShortCStr),
    /// A nameless `&` job's child pid (task #351): identifies the deque entry
    /// the firing arm reaps; there is no fd variable to release.
    Anon(sys::Pid),
}

/// One descriptor to poll, tied to the arm that requested it.
pub(crate) struct PollEntry {
    pub raw: i32,
    pub events: i16,
    pub revents: i16,
    pub ready_mask: i16,
    pub arm: usize,
    pub release: ReleaseKey,
    pub finished: bool,
    /// A pending arm's pidfd (task #49): ready means the arm child exited,
    /// so the round finalizes the pending arm instead of dispatching one.
    pub reap: bool,
}

impl PollEntry {
    /// A not-yet-polled entry: `revents` is zero until [`sys::poll`] fills it.
    pub(super) fn new(
        raw: i32,
        events: i16,
        ready_mask: i16,
        arm: usize,
        release: ReleaseKey,
        finished: bool,
    ) -> Self {
        Self {
            raw,
            events,
            revents: 0,
            ready_mask,
            arm,
            release,
            finished,
            reap: false,
        }
    }

    /// A pending arm's pidfd entry: `POLLIN` on the pidfd is the exit
    /// signal, the same bits a task's `finished` entry polls. `arm` is a
    /// sentinel — the round routes on `reap` before reading it.
    pub(super) fn reap(raw: i32) -> Self {
        Self {
            raw,
            events: sys::poll::POLLIN,
            revents: 0,
            ready_mask: sys::poll::POLLIN,
            arm: usize::MAX,
            release: ReleaseKey::None,
            finished: false,
            reap: true,
        }
    }
}

/// The resolved descriptors, `after` arms, and deadline of one poll round.
pub(crate) struct Round {
    pub entries: Vec<PollEntry>,
    pub after_arms: Vec<usize>,
    pub timeout: i32,
}
