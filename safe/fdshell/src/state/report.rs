//! The `:=` report channel (task #153): the child's way of telling the parent
//! which assignment a `:=` arm performed during its own argument expansion.
//!
//! `${name:=word}` has a side effect — the arm stores the expanded word in `name`
//! — and the store must survive into the **next** command, the way a plain
//! assignment does. A top-level simple command expands its words in the forked
//! launch child, so the write lands in the child's copy of the state and dies
//! there at `execve`. The recorder arms for that one expansion, the arm appends
//! each write it makes, and the child reports them over a dedicated socketpair
//! that also carries `$_` — the report-back architecture [`crate::last_arg`]
//! already uses — one message per write, tagged `:=`.
//!
//! The recorder is armed for the plain launch only, so every other context keeps
//! its transient write: pipeline stages, `$( … )`, backticks, subshells and
//! background jobs are subshells in bash too, and their `:=` writes never reach
//! the parent's state. What the parent applies, it applies through
//! [`ShellState::set_var`] with the same shell-boundary trace its own `:=` arm
//! writes, so the idiom answers bash's value and the trap boundary sees it — traps
//! run after the launch is reaped.
//!
//! The reports travel on a dedicated socketpair per plain launch (task #842),
//! never on the capture socket the `FDSHELL_SOCKET` hand-off exports: the
//! report socket is `SOCK_CLOEXEC` and is never `dup`ped into an exec, so no
//! exec'd program can reach the parent's report channel. The parent drains
//! the whole tail once the child has exited — EOF ends the drain.
//!
//! A `:=` arm that bails mid-expansion (an unbound name inside a word under
//! `set -u`) has written the names before the bail; the channel reports only
//! completed expansions, and bash's non-interactive exit makes the difference
//! unobservable from a `-c` run.

// mutants: --test-lib

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use sys::fork_cell::ForkCell;
use sys::{ImportedStr, Origin, ShortCStr, Trace};

use crate::error::child_process::ChildProcessError;
use crate::error::launch::LaunchError;

use super::ShellState;

mod socket;

/// The reserved tag of the report channel — the `:=` operator whose assignment
/// each message carries.
pub(crate) const TAG: &[u8] = b":=";

/// One recorded write: the name the arm stored into, and the value it stored.
pub(crate) type Write = (ShortCStr, ShortCStr);

impl ShellState {
    /// Arm the recorder for the one expansion the plain-launch child owns.
    pub(crate) fn arm_report(&mut self) {
        self.report = Some(Vec::new());
    }

    /// Append one `:=` write, right after the arm's own `set_var`. Unarmed — the
    /// parent, and every nested context — records nothing, so the write stays with
    /// the process that made it.
    pub(crate) fn record_report(&mut self, name: ShortCStr, value: ShortCStr) {
        if let Some(writes) = &mut self.report {
            writes.push((name, value));
        }
    }

    /// Take the recorded writes, leaving the recorder unarmed.
    pub(crate) fn take_report(&mut self) -> Vec<Write> {
        self.report.take().unwrap_or_default()
    }
}

/// Arm the recorder in the child's own copy of the state; the borrow ends inside
/// this call, before the expansion re-borrows the cell (LESSONS).
// #[gamma::skip(try.propagate_to_unwrap, reason = "a ForkCell borrow only fails on a poisoned cell, which no caller constructs", tag = "unreachable")]
pub(crate) fn arm(cell: &ForkCell<ShellState>) -> Result<(), Report<ChildProcessError>> {
    let mut state = cell
        .borrow_mut()
        .change_context(ChildProcessError::BorrowFailed)?;
    state.arm_report();
    Ok(())
}

/// Report every recorded write to the parent, one message each, in the order the
/// arms made them: the child sends these beside its `$_` report, after the
/// expansion recorded them and before the command itself runs.
// #[gamma::skip(try.propagate_to_unwrap, reason = "the borrow only fails on a poisoned cell, which no caller constructs; the send error is pinned by `flush_reports_a_send_failure`", tag = "unreachable")]
pub(crate) fn flush(
    cell: &ForkCell<ShellState>,
    sock: &sys::LocalFd,
) -> Result<(), Report<ChildProcessError>> {
    let writes = {
        let mut state = cell
            .borrow_mut()
            .change_context(ChildProcessError::BorrowFailed)?;
        state.take_report()
    };
    for write in &writes {
        socket::send(sock, write)?;
    }
    Ok(())
}

/// Apply the reports the child left on its dedicated report socket, after the
/// first message (`$_` or the fatal tag) was read — the child sends that first,
/// so the order is preserved. The reports are the whole tail; EOF, at the
/// child's exit or exec, ends the drain.
pub(crate) fn drain(
    sock: &sys::LocalFd,
    child_pid: sys::Pid,
    state: &mut ShellState,
) -> Result<(), Report<LaunchError>> {
    while let Some(write) = socket::recv(sock, child_pid)? {
        apply(state, write);
    }
    Ok(())
}

/// Commit the reports a stopped or background launch child left on its
/// dedicated report socket, once a resume or a reap has waited it out: consume
/// the first message (`$_` or a fatal tag — the child already printed a fatal
/// report, and a stopped child sent neither) and drain the `:=` tail. The
/// `$_` word is discarded: a resumed job's last word was never committed by
/// the capture loop either, and a background job's must not reach the parent.
pub(crate) fn drain_resumed(
    sock: &sys::LocalFd,
    child_pid: sys::Pid,
    state: &mut ShellState,
) -> Result<(), Report<LaunchError>> {
    let _ = crate::fatal::first(sock, child_pid)?;
    drain(sock, child_pid, state)
}

/// Commit one reported write the way the parent-side `:=` arm commits its own —
/// and the way a plain assignment does: the array's element 0 when the name
/// holds an array (task #721's `printf -v` row measured against bash), the
/// scalar store otherwise.
fn apply(state: &mut ShellState, (name, value): Write) {
    let imported = ImportedStr::new(value, Trace::boundary(Origin::Shell));
    if state.holds_str_array(&name) {
        state.set_str_element(&name, 0, imported);
    } else {
        state.set_var(name, imported);
    }
}

#[cfg(test)]
mod tests;
