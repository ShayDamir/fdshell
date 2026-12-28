// mutants: --include-test fdshell --include-test wait
mod reap;

use crate::capture::Capture;
use crate::error::task::TaskError;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::siginfo::WaitStatus;

pub struct Task {
    pub pidfd: sys::LocalFd,
    pub capture_fd: Option<sys::LocalFd>,
    /// The launch child's dedicated `$_`/`:=` report channel (task #842),
    /// drained on a resume or a reap, like `capture_fd`.
    pub report_fd: Option<sys::LocalFd>,
    pub child_pid: sys::Pid,
    pub captures: Vec<Capture>,
    /// The job's command line, written by the creation site as the statement
    /// text it was handed (the `&>&name` site keeps the redirect, a plain-`&`
    /// site has already lost the `&` to the splitter). Nothing here normalises
    /// it; the `jobs` builtin owns the rendering.
    pub cmd: ShortCStr,
    /// Launch order across both job tables (POSIX `+`/`-`), stamped by `Jobs`
    /// when it inserts the task — a caller's value is overwritten. `Jobs` owns
    /// the counter, so a forked child's stamps die with it.
    pub launch_seq: u64,
}

impl Task {
    /// The nameless async job's record (`run::async_job`): no capture channel,
    /// no report channel, no captures — the child re-enters the foreground
    /// path and reports through its own launches.
    // #[gamma::skip(literal.int_increment, reason = "Jobs stamps the launch_seq at insert, overwriting this value", tag = "equivalent")]
    pub(crate) fn anon(pidfd: sys::LocalFd, child_pid: sys::Pid, cmd: ShortCStr) -> Self {
        Self {
            pidfd,
            capture_fd: None,
            report_fd: None,
            child_pid,
            captures: Vec::new(),
            cmd,
            launch_seq: 0,
        }
    }
}

// #[gamma::skip(try.propagate_to_unwrap, reason = "reaping a live pidfd cannot fail in a test; no failure is injectable", tag = "unreachable")]
pub fn try_wait(
    args: &[ShortCStr],
    state: &mut ShellState,
) -> Result<WaitStatus, Report<TaskError>> {
    match args.first() {
        Some(arg) => {
            let key = arg.strip_prefix(b"&").ok_or(TaskError::BadArg)?;
            let task = state.jobs.remove_named(&key).ok_or(TaskError::NotFound)?;
            reap::reap(task, state)
        }
        None => reap::wait_all(state),
    }
}

/// POSIX `wait [pid…]`: reap the named pids (every job when no argument) and
/// return the last reaped status (POSIX: no operands → 0, see [`reap::wait_all`]).
/// A pid search covers the named jobs first, then the plain-`&` jobs
/// (`wait $!` of an async command — task #326). A non-numeric argument is
/// `BadPid`; an unknown pid is `NotFound`.
// #[gamma::skip(try.propagate_to_unwrap, reason = "reaping a live pidfd cannot fail in a test; no failure is injectable", tag = "unreachable")]
pub fn posix_wait(
    args: &[ShortCStr],
    state: &mut ShellState,
) -> Result<WaitStatus, Report<TaskError>> {
    if args.is_empty() {
        return reap::wait_all(state);
    }
    // #[gamma::skip(literal.int_increment, reason = "args is non-empty here, so the first loop iteration overwrites the initial value", tag = "equivalent")]
    let mut last = WaitStatus::Exited(0);
    for arg in args {
        let pid: i32 = arg
            .parse()
            .change_context(TaskError::BadPid { arg: arg.clone() })?;
        let target = sys::Pid::from_raw(pid);
        let task = state
            .jobs
            .remove_by_pid(target)
            .ok_or(TaskError::NotFound)?;
        last = reap::reap(task, state)?;
    }
    Ok(last)
}

/// The door the `jobs` listing knocks on after it has reported a terminated
/// job (task #675): removal from either table hands back a `Task`, and the only
/// exit for one is a reap — dropping it would close the pidfd and leave the
/// child unreaped (LESSONS: "Report-then-forget removal must reap"). The reaped
/// status stays here: `jobs` answers its own rc whatever it reaps, the way the
/// no-operand `wait` form does.
// #[gamma::skip(try.propagate_to_unwrap, reason = "reaping a live pidfd cannot fail in a test; no failure is injectable", tag = "unreachable")]
pub(crate) fn reap_reported(task: Task, state: &mut ShellState) -> Result<(), Report<TaskError>> {
    reap::reap(task, state)?;
    Ok(())
}

#[cfg(test)]
mod tests;
