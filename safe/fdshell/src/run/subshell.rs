// mutants: -C --lib -C --test -C subshell -- -E 'test(/^run::subshell::/) | binary(subshell)'
//! The `( … )` subshell command (task #316): fork the shell so the child runs
//! the body through the identical script path inside its copy of `ShellState`
//! — the assignments, `cd` and fd state die with it — and the parent reaps it
//! and records its status. The fork is `ForkCell::fork_pidfd`'s, the single
//! choke point (LESSONS: a held `RefMut` poisons the child's and the parent's
//! nested borrows, so no cell borrow crosses the fork). No job record: a
//! foreground subshell is not a job (bash parity).

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::subshell_block::SubshellBlock;
use crate::state::ShellState;
use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

/// Run the subshell: the child opens the tail's redirect scope, runs the body
/// one nesting level deeper and exits with its status; the parent waits, records
/// the status and the child's times (the `postlaunch::finish_cmd` convention),
/// and returns no loop control — an escaped `LoopControl` dies with the child
/// (async_job's documented rule), and `exit` itself `sys::exit`s inside the
/// intercept.
pub(crate) fn run_subshell(
    sub: &SubshellBlock,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    let (_child_pid, pidfd) = cell.fork_pidfd().change_context(CmdError::Launch)?;
    let Some(pidfd) = pidfd else {
        run_and_exit(sub, cell);
    };
    // The wait is best-effort, the command-substitution's rule: a child that
    // cannot be reaped leaves the shell's status as it was.
    if let Ok((status, times)) = pidfd.wait_pidfd_rusage()
        && let Ok(mut state) = cell.borrow_mut()
    {
        state.add_child_times(times);
        state.record_status(status);
    }
    Ok(None)
}

/// The child side: the redirect scope, the body, then `_exit` with the child's
/// own status. An error prints its report like `async_job`'s child does and
/// exits 1 (the shell convention for a command error whose status the child
/// itself determines).
fn run_and_exit(sub: &SubshellBlock, cell: &ForkCell<ShellState>) -> ! {
    // bash reseeds its subshells; this fork does too (task #651).
    crate::random::reseed_after_fork(cell);
    let scope = match crate::redirect::Scope::open(&sub.redirects, cell) {
        Ok(scope) => scope,
        Err(report) => {
            if !crate::run::failing::is_fatal_expansion(&report) {
                let _ = writeln!(crate::io::Stderr, "{report:?}");
            }
            sys::exit(1);
        }
    };
    let result = scope.run(|| {
        crate::nest::deeper(cell, CmdError::NestingTooDeep, || {
            crate::script::run_script(&sub.body, cell)
        })
    });
    match result {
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
fn last_status_code(cell: &ForkCell<ShellState>) -> i32 {
    cell.borrow()
        .map(|state| state.last_status.exit_code())
        .unwrap_or(1)
}

#[cfg(test)]
mod tests;
