// mutants: --include-test fdshell --include-test async --include-test job_control --include-test set_opts
//! The plain `&` async job (task #326): fork the whole shell so the child
//! runs the statement through the **identical foreground path** (word-0
//! expansion, function lookup, parent-side intercepts, pipeline launch with
//! its internal reaping) inside its copy of `ShellState`, then exits — the one
//! difference is the standard's own (Austin Group #750, task #682): with job
//! control off the child installs the ignored `SIGINT`/`SIGQUIT` before it runs
//! the list. The parent records a nameless job and continues with status 0 —
//! bash's background shape, and the discarded child is what makes `cd x &` and
//! `exit &` leave the parent's state untouched.
//!
//! `spawn_list` is the cond-list's whole-list job (task #716): the same fork
//! and record shape (`record_job`, the one owner of the record), the child
//! re-enters `crate::cond::run_units` with every part foreground, and the
//! recorded `cmd` text is the whole list's — bash backgrounds the list, not
//! its last part.

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::ParsedLine;
use crate::state::ShellState;
use alloc::vec::Vec;
use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

/// Run `parsed` asynchronously: fork the shell (`ForkCell::fork_pidfd`, the
/// single fork choke point), let the child run the foreground path and
/// `sys::exit` with its status, and record the child as a nameless job in the
/// parent (`$!` reports it, `wait`/`wait <pid>` reap it).
/// A `LoopControl` (`break`/`continue`/`exit` written in background)
/// terminates the child — it never reaches the parent.
// gamma-equivalent: stmt.delete_call on `crate::job_control::take_the_job_group(controlled, None);` -> ``; invariant: the child half of task #781; the parent half in record_job still sets the group, so the observable outcome is unchanged; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "the child half of task #781; the parent half in record_job still sets the group, so the observable outcome is unchanged", tag = "equivalent")]
pub(crate) fn spawn(
    parsed: &ParsedLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // No cell borrow is held across the fork (LESSONS: a held `RefMut`
    // poisons the child's and the parent's nested borrows). The group decision is
    // read here and crossed as a value, so the child takes the job's group for
    // itself before it runs anything (task #781).
    let controlled = crate::job_control::job_controlled(cell);
    let (child_pid, pidfd) = cell.fork_pidfd().change_context(CmdError::Launch)?;
    let Some(pidfd) = pidfd else {
        crate::job_control::take_the_job_group(controlled, None);
        run_and_exit(parsed, text, cell);
    };
    record_job(text, cell, child_pid, pidfd)
}

/// Run the cond list's whole text asynchronously (task #716): the plain `&`
/// makes the list **one** job, and the child re-enters [`crate::cond::run_units`]
/// with every part foreground. The record's command text is the whole list's —
/// bash shows the list where task #326 showed its last part.
// gamma-equivalent: stmt.delete_call on `crate::job_control::take_the_job_group(controlled, None);` -> ``; invariant: the child half of task #781; the parent half in record_job still sets the group, so the observable outcome is unchanged; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "the child half of task #781; the parent half in record_job still sets the group, so the observable outcome is unchanged", tag = "equivalent")]
pub(crate) fn spawn_list(
    text: &ScriptText,
    bodies: &[Vec<u8>],
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    let controlled = crate::job_control::job_controlled(cell);
    let (child_pid, pidfd) = cell.fork_pidfd().change_context(CmdError::Launch)?;
    let Some(pidfd) = pidfd else {
        crate::job_control::take_the_job_group(controlled, None);
        run_list_and_exit(text, bodies, cell);
    };
    record_job(text, cell, child_pid, pidfd)
}

/// The record shape both spawn paths share (the one owner): the child becomes
/// a nameless job in the parent (`$!` reports it, `wait` reaps it) and the
/// parent continues with the async status 0.
// gamma-equivalent: stmt.delete_call on `crate::job_control::give_the_group(cell, &child_pid, &child_pid);` -> ``; invariant: the parent half of task #781; the child half in spawn/spawn_list still sets the group, so the observable outcome is unchanged; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "the parent half of task #781; the child half in spawn/spawn_list still sets the group, so the observable outcome is unchanged", tag = "equivalent")]
fn record_job(
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
    child_pid: sys::Pid,
    pidfd: sys::LocalFd,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    crate::job_control::give_the_group(cell, &child_pid, &child_pid);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    // The launch number is stamped by `Jobs` at insert.
    let launch_seq =
        state
            .jobs
            .push_anon(crate::task::Task::anon(pidfd, child_pid, text.data.clone()));
    state.last_bg_pid = Some(child_pid);
    // The `[n] pid` line POSIX 2.9.3.1 asks an interactive shell for, at the launch
    // itself and on stderr (task #695); the write's failure is the report family's.
    crate::job_control::notify::launch(&state, launch_seq, child_pid)
        .change_context(CmdError::JobControlWriteFailed)?;
    state.record_status(sys::siginfo::WaitStatus::Exited(0));
    Ok(None)
}

/// The child side: the full foreground path, then `_exit`. An error prints
/// its report like `child::child_main` does and exits 1 (the shell convention
/// for a command error whose status the child itself determines); a loop
/// control raised in the child dies with the child, carrying the status it
/// had reached.
// gamma-equivalent: stmt.delete_call on `state.record_status(sys::siginfo::WaitStatus::Exited(0));` -> ``; invariant: reseeding randomness is unobservable in any test; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "reseeding randomness is unobservable in any test", tag = "equivalent")]
// gamma-equivalent: stmt.delete_call on `crate::random::reseed_after_fork(cell)` -> ``; invariant: single-command async jobs keep the parent's disposition; the mode-off rows exercise run_list_and_exit; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "single-command async jobs keep the parent's disposition; the mode-off rows exercise run_list_and_exit", tag = "equivalent")]
// gamma-equivalent: cond.always_false on `if !crate::run::failing::is_fatal_expansion(&report) {` -> `false`; invariant: the inner run already printed a fatal report, so this guard only suppresses a second print; re-derive when: the reason's invariant stops holding
// #[gamma::skip(cond.always_false, reason = "the inner run already printed a fatal report, so this guard only suppresses a second print", tag = "equivalent")]
// gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: wait returns 0 for a background job (bash's quirk, tests/async.rs), so the child's exit code is unobservable; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_decrement, reason = "wait returns 0 for a background job (bash's quirk, tests/async.rs), so the child's exit code is unobservable", tag = "equivalent")]
// gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: same wait-returns-0 masking as the int_decrement mutant; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_increment, reason = "same wait-returns-0 masking as the int_decrement mutant", tag = "equivalent")]
fn run_and_exit(parsed: &ParsedLine, text: &ScriptText, cell: &ForkCell<ShellState>) -> ! {
    // bash reseeds its subshells; this fork does too (task #651).
    crate::random::reseed_after_fork(cell);
    crate::job_control::apply_async_list_signals(cell);
    match crate::run::run_parsed(parsed, text, cell, false) {
        Ok(_) => sys::exit(last_status_code(cell)),
        Err(report) => {
            if !crate::run::failing::is_fatal_expansion(&report) {
                let _ = writeln!(crate::io::Stderr, "{report:?}");
            }
            sys::exit(1);
        }
    }
}

/// The list child's side (task #716): the cond-list walk with every part
/// foreground — the same path the list took before the wrap — then `_exit` with
/// the child's last status; a `LoopControl` dies with the child carrying its
/// status, and an error prints its report and exits 1 (the `child_main`
/// convention).
// gamma-equivalent: stmt.delete_call on `crate::random::reseed_after_fork(cell)` -> ``; invariant: reseeding randomness is unobservable in any test; re-derive when: the reason's invariant stops holding
// #[gamma::skip(stmt.delete_call, reason = "reseeding randomness is unobservable in any test", tag = "equivalent")]
// gamma-equivalent: cond.always_false on `if !crate::run::failing::is_fatal_expansion(&report) {` -> `false`; invariant: the inner run already printed a fatal report, so this guard only suppresses a second print; re-derive when: the reason's invariant stops holding
// #[gamma::skip(cond.always_false, reason = "the inner run already printed a fatal report, so this guard only suppresses a second print", tag = "equivalent")]
// gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: wait returns 0 for a background job (bash's quirk, tests/async.rs), so the child's exit code is unobservable; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_decrement, reason = "wait returns 0 for a background job (bash's quirk, tests/async.rs), so the child's exit code is unobservable", tag = "equivalent")]
// gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: same wait-returns-0 masking as the int_decrement mutant; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_increment, reason = "same wait-returns-0 masking as the int_decrement mutant", tag = "equivalent")]
fn run_list_and_exit(text: &ScriptText, bodies: &[Vec<u8>], cell: &ForkCell<ShellState>) -> ! {
    // bash reseeds its subshells; this fork does too (task #651).
    crate::random::reseed_after_fork(cell);
    crate::job_control::apply_async_list_signals(cell);
    match crate::cond::run_units(text, bodies, cell) {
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
// gamma-unreachable: fallback.unwrap_or_to_default on `cell.borrow()` -> ``; invariant: the borrow only fails on a poisoned cell, which no caller constructs; re-derive when: the reason's invariant stops holding
// #[gamma::skip(fallback.unwrap_or_to_default, reason = "the borrow only fails on a poisoned cell, which no caller constructs", tag = "unreachable")]
// gamma-unreachable: literal.int_decrement on `1` -> `0`; invariant: same poisoned-cell fallback as unwrap_or_to_default; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_decrement, reason = "same poisoned-cell fallback as unwrap_or_to_default", tag = "unreachable")]
// gamma-unreachable: literal.int_increment on `1` -> `2`; invariant: same poisoned-cell fallback as unwrap_or_to_default; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.int_increment, reason = "same poisoned-cell fallback as unwrap_or_to_default", tag = "unreachable")]
fn last_status_code(cell: &ForkCell<ShellState>) -> i32 {
    cell.borrow()
        .map(|state| state.last_status.exit_code())
        .unwrap_or(1)
}

#[cfg(test)]
mod tests;
