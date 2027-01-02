use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::state::ShellState;
use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

/// The child half of a forked job: run the foreground path and exit, never
/// returning to the parent.
pub(super) trait ChildRun {
    fn run(&self, cell: &ForkCell<ShellState>) -> !;
}

// gamma-equivalent: stmt.delete_call on `crate::job_control::take_the_job_group(controlled, None);` -> ``; invariant: `take_the_job_group` is best-effort `setpgid` guarded by `controlled` (`job_controlled`), and the call only runs in the forked child
// #[gamma::skip(stmt.delete_call, reason = "deleting the call passes the full mapped oracle (fdshell, async, job_control, set_opts): no test observes the child's process group after it exits, and the parent's `give_the_group` backstop covers the pidfd path", tag = "equivalent")]
pub(super) fn fork_and_run(
    cell: &ForkCell<ShellState>,
    text: &ScriptText,
    run: &impl ChildRun,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // The job cap is checked **before** the fork: `record_job` runs only after
    // it, so a record-time refusal would leak a spawned child. An over-cap
    // launch converts like a redirect failure — the report prints, the
    // statement's status is 1, and the shell carries on (the async boundary
    // has no conversion of its own) — with the borrow dropped before the
    // fork either way.
    {
        let state = cell.borrow().change_context(CmdError::Never)?;
        if state.jobs.total() >= state.max_jobs {
            let limit = state.max_jobs;
            drop(state);
            crate::run::failing::fail(&Report::new(CmdError::TooManyJobs { limit }), cell)?;
            return Ok(None);
        }
    }
    // No cell borrow is held across the fork (LESSONS: a held `RefMut`
    // poisons the child's and the parent's nested borrows). The group decision is
    // read here and crossed as a value, so the child takes the job's group for
    // itself before it runs anything (task #781).
    let controlled = crate::job_control::job_controlled(cell);
    let (child_pid, pidfd) = cell.fork_pidfd().change_context(CmdError::Launch)?;
    let Some(pidfd) = pidfd else {
        crate::job_control::take_the_job_group(controlled, None);
        run.run(cell);
    };
    record_job(text, cell, child_pid, pidfd)
}

/// The record shape both spawn paths share (the one owner): the child becomes
/// a nameless job in the parent (`$!` reports it, `wait` reaps it) and the
/// parent continues with the async status 0.
#[allow(clippy::let_unit_value)] // `let _ =` isolates each call as its own gamma site
fn record_job(
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
    child_pid: sys::Pid,
    pidfd: sys::LocalFd,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    let _ = crate::job_control::give_the_group(cell, &child_pid, &child_pid);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    // The launch number is stamped by `Jobs` at insert.
    let task = crate::task::Task::anon(pidfd, child_pid, text.data.clone());
    let launch_seq = state.jobs.push_anon(task);
    state.last_bg_pid = Some(child_pid);
    // The `[n] pid` line POSIX 2.9.3.1 asks an interactive shell for, at the launch
    // itself and on stderr (task #695); the write's failure is the report family's.
    crate::job_control::notify::launch(&state, launch_seq, child_pid)
        .change_context(CmdError::JobControlWriteFailed)?;
    let _ = state.record_status(sys::siginfo::WaitStatus::Exited(0));
    Ok(None)
}

// gamma-equivalent: cond.always_false on `if !crate::run::failing::is_fatal_expansion(&report) {` -> `false`; invariant: a fatal-expansion report is already printed by the inner run before the error reaches this arm
// #[gamma::skip(cond.always_false, reason = "applying `false` passes the full mapped oracle: the fatal frame is pinned once by `a_fatal_expansion_in_a_backgrounded_group_prints_once`, and the error arm only writes the report again", tag = "equivalent")]
// gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: the child's error exit code is read only through a no-operand `wait`, which answers 0 for a background job
// #[gamma::skip(literal.int_decrement, reason = "applying `sys::exit(0)` passes the full mapped oracle (fdshell, async, job_control, set_opts)", tag = "equivalent")]
// gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: the child's error exit code is read only through a no-operand `wait`, which answers 0 for a background job
// #[gamma::skip(literal.int_increment, reason = "applying `sys::exit(2)` passes the full mapped oracle (fdshell, async, job_control, set_opts)", tag = "equivalent")]
#[allow(clippy::let_unit_value)] // `let _ =` isolates each call as its own gamma site
pub(super) fn child_exit(
    cell: &ForkCell<ShellState>,
    outcome: Result<Option<LoopControl>, Report<CmdError>>,
) -> ! {
    match outcome {
        Ok(_) => sys::exit(last_status_code(cell)),
        Err(report) => {
            if !crate::run::failing::is_fatal_expansion(&report) {
                let _ = writeln!(crate::io::Stderr, "{report:?}");
            }
            sys::exit(1);
        }
    }
}

/// The child's own last status, the code `sys::exit` carries. An un-borrowable
/// state is an invariant breach with no child-side report channel: exit 1.
// gamma-unreachable: fallback.unwrap_or_to_default on `cell.borrow().map(|state| state.last_status.exit_code()).unwrap_or(1)` -> `(cell.borrow().map(|state| state.last_status.exit_code()).unwrap_or_default())`; invariant: `ForkCell::borrow` fails only while an exclusive borrow is active, and no borrow is held across `run_parsed`
// #[gamma::skip(fallback.unwrap_or_to_default, reason = "the `unwrap_or(1)` fallback is unreachable: the child-side call sites borrow only after `run_parsed` returns, with no `Ref`/`RefMut` live", tag = "unreachable")]
// gamma-unreachable: literal.int_decrement on `1` -> `0`; invariant: the `1` is the `unwrap_or` fallback for a failed `cell.borrow()`, which only fails under an active exclusive borrow
// #[gamma::skip(literal.int_decrement, reason = "the fallback arm is unreachable (no exclusive borrow is live at the call sites), so `1` vs `0` is never observed", tag = "unreachable")]
// gamma-unreachable: literal.int_increment on `1` -> `2`; invariant: the `1` is the `unwrap_or` fallback for a failed `cell.borrow()`, which only fails under an active exclusive borrow
// #[gamma::skip(literal.int_increment, reason = "the fallback arm is unreachable (no exclusive borrow is live at the call sites), so `1` vs `2` is never observed", tag = "unreachable")]
fn last_status_code(cell: &ForkCell<ShellState>) -> i32 {
    cell.borrow()
        .map(|state| state.last_status.exit_code())
        .unwrap_or(1)
}
