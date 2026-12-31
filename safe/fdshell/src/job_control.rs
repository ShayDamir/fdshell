// mutants: --include-test fdshell --include-test job_control --include-test async

//! Job control's decisions (task #18): which runs get it, which process group a job
//! owns, whose group holds the terminal while a job runs, and what an asynchronous list
//! inherits from the shell (Austin Group #750, tasks #682 and #919): the ignored
//! `SIGINT`/`SIGQUIT` dispositions and, with the mode off, a `/dev/null` stdin. The
//! decisions are data and are pinned in-process in `job_control/tests.rs`; the
//! syscalls stay thin here and are pinned by the pty rows of `tests/job_control.rs`
//! and the e2e rows of `tests/async.rs` — the map names the `async` binary for the
//! applier's rows, which are the only ones that can see the disposition it installs.
//!
//! A job's group is **two halves of one decision** (task #781): the forking process
//! decides it as a value that crosses the fork (`job_controlled`), the job's first
//! process takes the group for itself before it execs (`take_the_job_group`, the half
//! that cannot lose), and the parent's `setpgid` after the fork (`give_the_group`) is
//! the backstop rather than the race-free half.
//!
//! The terminal mode is not decided here: the prompt session saves the cooked mode and
//! restores it before it dispatches the line, so a job already runs with the mode the
//! session saved — the middle three steps of bash's sequence (restore, hand over, run)
//! are that session's, and the hand-over is this module's.

use sys::fork_cell::ForkCell;
use sys::setpgid::{ProcessGroup, setpgid};
use sys::signal::Action;
use sys::signalfd::{SIGINT, SIGQUIT};

use crate::state::ShellState;

impl ShellState {
    /// The mode **is** the monitor bit (`set -m` / `set -o monitor`, task #684); the
    /// interactive seed is what seeds it on. Measured against bash 5.3.20 on this host
    /// (2026-12-02): `set -m` in a non-interactive shell gives every job it launches its
    /// own group with no tty anywhere, and `set +m` inside an interactive bash really does
    /// turn the mode back off. The pid half is the shell-itself rule, unchanged: a forked
    /// `$(…)` subshell is not the shell, and bash leaves its children in the group they
    /// were born into (measured against bash 5.3.9: the subshell and the command it runs
    /// share the shell's group, while a foreground job, a pipeline and a backgrounded job
    /// each own one).
    pub(crate) fn job_control(&self, self_pid: &sys::Pid) -> bool {
        self.monitor() && self_pid == &self.shell_pid
    }

    /// Hand the terminal to the group a foreground job owns, for the duration of its run
    /// (task #18). The prompt session has already put the terminal back into the mode the child
    /// inherits — the module doc keeps that rule — so this call is the whole hand-over. Background
    /// jobs get none: the kernel stops them when they touch the terminal, which is what produces
    /// the `Stopped` rows the shell reports. Best-effort like every call here: `EPERM` is the answer
    /// of a caller whose session does not own the terminal, and `ENOTTY` of one that has no terminal
    /// (a shell that started off a terminal says so aloud in bash and says nothing here — README).
    pub(crate) fn hand_over(&self, group: &ProcessGroup) {
        if let Some(ref tty) = self.tty {
            let _ = tty.tcsetpgrp(group);
        }
    }

    /// Take the terminal back for the group the shell runs in, once the job is gone (task #18).
    /// Without it the next thing the shell does — read the terminal for the next line — is a read
    /// made by a group that does not hold the terminal, and the kernel stops the shell for it.
    pub(crate) fn reclaim(&self) {
        if let Some(ref tty) = self.tty
            && let Ok(own) = ProcessGroup::of_self()
        {
            let _ = tty.tcsetpgrp(&own);
        }
    }
}

/// Austin Group #750's decision, as data: with the mode **off**, the commands of an
/// asynchronous list inherit from the shell a signal action of **ignored** for `SIGINT` and
/// `SIGQUIT` and read their stdin from `/dev/null` (task #919); in every other case they
/// inherit the shell's own actions and stdin, which an ordinary fork already carries here
/// (task #585), so the applier installs nothing.
///
/// The predicate is fed the **shell's own pid**, never `getpid()`: this decision is read in the
/// forked child, where the two differ, and the child's own pid would silently turn the mode off
/// for its lists. Pinned in `job_control/tests.rs`.
pub(crate) fn async_list_ignores(state: &ShellState) -> bool {
    !state.job_control(&state.shell_pid)
}

/// The two conditions #750 names — each one pinned by its own row of `tests/async.rs`.
const ASYNC_IGNORED: [i32; 2] = [SIGINT, SIGQUIT];

/// The child side of the same rule, run right after the fork of an asynchronous list, so the
/// inheritance reaches every command of the list: an `exec`'d image keeps an ignored disposition
/// across `execve`, and a pipeline's stages fork from here. `Action::Ignore`, never
/// `Action::Record` — the standard asks for the **discard** disposition, and a handler would run
/// the trap table, the very thing #750 took away for this case. It also marks the child's
/// `/dev/null` stdin (task #919) pending; [`async_stdin::apply_pending_async_stdin`] applies it on the
/// statement the child actually parses. Best-effort like every call here, and the borrow is
/// over before the syscalls (LESSONS: "Never hold a ForkCell borrow across a
/// recursive call that re-borrows").
pub(crate) fn apply_async_inheritance(cell: &ForkCell<ShellState>, single_part: bool) {
    let decide = cell.borrow().is_ok_and(|state| async_list_ignores(&state));
    if decide {
        for sig in ASYNC_IGNORED {
            let _ = sys::signal::set_action(sig, Action::Ignore);
        }
    }
    if let Ok(mut state) = cell.borrow_mut() {
        state.async_stdin_pending = Some(single_part);
    }
}

/// The group a job owns: its id is the pid of the job's **first** process. A one-member
/// job's group id therefore equals that process's pid, and every later stage of a
/// pipeline job is moved into the first stage's group.
pub(crate) fn job_group(leader: &sys::Pid) -> ProcessGroup {
    ProcessGroup::from_leader(leader)
}

/// The decision the **forking** process makes about the group a job it is about to fork
/// will own: the mode bit and the shell-itself rule, read here so the child carries it
/// across the fork as a value (task #781). `sys::env` has no `getppid`, and a child-side
/// re-derivation from `shell_pid` would diverge for a subshell's own launches — an async
/// job's foreground command would start owning groups where today it stays in the async
/// child's group. The borrow is over before the fork (LESSONS: "Never hold a ForkCell
/// borrow across a recursive call that re-borrows"), and a borrow failure answers
/// `false`, the shape `give_the_group`'s `let Ok(state) = … else return` already had.
pub(crate) fn job_controlled(cell: &ForkCell<ShellState>) -> bool {
    cell.borrow()
        .is_ok_and(|state| state.job_control(&sys::env::getpid()))
}

/// The child-side half of the group arrangement (task #781): the job's **first** process
/// takes the group for itself, before anything it execs or dispatches. This is the half
/// that cannot lose — a freshly forked child is never a session or group leader, so its
/// own `setpgid` into the group it owns has no failure path, and the group exists before
/// the exec at any load, which is what makes `fg`/`bg`'s group signal find a group.
///
/// `leader` is `None` for a one-member job — the group is the child's own pid — and the
/// first stage's pid for a later pipeline stage, which joins the leader's group. A stage
/// whose join lands **before** the leader's group exists answers `EPERM` and keeps the
/// group it was born into (probed: joining a pgid no member has created yet is refused);
/// that residual is narrower than the parent-side-only shape it replaces — two independent
/// attempts instead of one — and is bash's own measured shape.
///
/// Silent, like every call here: with the child's half in place the parent's `EACCES`
/// becomes the *expected* answer of a won race on every loaded launch, so reporting
/// either half would put a line on stderr for every successful job.
pub(crate) fn take_the_job_group(controlled: bool, leader: Option<&sys::Pid>) {
    if !controlled {
        return;
    }
    let me = sys::env::getpid();
    let group = leader.map_or_else(|| job_group(&me), job_group);
    let _ = setpgid(&me, &group);
}

/// The parent-side `setpgid` after the fork — the **backstop**, not the race-free half
/// (task #781): the child takes the group for itself before it execs
/// ([`take_the_job_group`]), and bash runs both halves (measured 5.3.20 on this host: a
/// parent and a child call for every stage of a pipeline, the child's before its
/// `execve`). Every run the shell-in-the-mode launches is a job and gets a group: a single
/// command, every stage of a pipeline, a backgrounded job, and — where bash parts company
/// — the command of a command substitution too, because fdshell runs that through the same
/// launch path (measured against bash 5.3.9, which leaves a substitution's processes in the
/// shell's group; README records the divergence).
///
/// `leader` is the job's first process: the child itself for a one-member job, the first
/// stage for a pipeline. A failure changes nothing the shell can act on — the job is already
/// forked and its group is only an arrangement about the terminal — so the call is
/// best-effort.
pub(crate) fn give_the_group(cell: &ForkCell<ShellState>, child: &sys::Pid, leader: &sys::Pid) {
    if !job_controlled(cell) {
        return;
    }
    let _ = setpgid(child, &job_group(leader));
}

/// Job control's startup step, run once by the seed while the terminal is still simply
/// the shell's: the interactive shell takes a process group of its own — its id is the
/// shell's pid, the group bash's `ps` rows show — and asks the terminal for it. It takes
/// bash's `SIGTTOU` disposition with them, because every later hand-over ends with a
/// reclaim made from a group that no longer holds the terminal. Both calls are
/// best-effort: a shell that cannot have them runs on inside the group it was born
/// into, which is where bash says so aloud (`cannot set terminal process group` and `no
/// job control in this shell`) and fdshell says nothing (README records the divergence).
///
/// This step stays behind the **interactive** flag, not the monitor bit: measured
/// against bash 5.3.20 on this host (2026-12-02), a non-interactive bash with `-m` on a
/// pty does not take a group of its own — `set -m` moves the group decision for *jobs*,
/// never the shell's own group (task #684).
///
/// Stays free: `repl/run/seed.rs`'s startup seed is its only caller, so the census's
/// multi-file criterion is not met (LESSONS: "A predicate whose only data is the
/// domain type's state is a method").
pub(crate) fn take_the_group(state: &ShellState) {
    let me = sys::env::getpid();
    if !state.interactive {
        return;
    }
    // The disposition bash has for `SIGTTOU` — measured 2026-12-01: an interactive bash's
    // `SigIgn` carries `SIGTSTP`, `SIGTTIN` and `SIGTTOU`, in the harness's shape and as a real
    // pty session leader. It is what makes the *reclaim* after a job legal: `tcsetpgrp` from a
    // group that no longer holds the terminal is policed with `SIGTTOU`, and with the default
    // disposition it stops the shell (LESSONS: "Test tty-gated behavior from safe-crate
    // integration tests via `script`"). Ignored, the call simply works — no handler, and the
    // architecture's rule that handlers only flag stays untouched.
    let _ = sys::signal::set_action(sys::signalfd::SIGTTOU, Action::Ignore);
    let own = job_group(&me);
    if let Some(ref tty) = state.tty {
        // The terminal first: `tcsetpgrp` answers `EPERM` from a background group, which is
        // what the group call would leave here (measured: swapping the two stops the shell).
        let _ = tty.tcsetpgrp(&own);
    }
    let _ = setpgid(&me, &own);
}

pub(crate) mod async_stdin;
pub(crate) mod notify;

#[cfg(test)]
mod tests;
