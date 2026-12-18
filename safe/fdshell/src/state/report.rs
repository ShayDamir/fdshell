//! The `:=` report channel (task #153): the child's way of telling the parent
//! which assignment a `:=` arm performed during its own argument expansion.
//!
//! `${name:=word}` has a side effect — the arm stores the expanded word in `name`
//! — and the store must survive into the **next** command, the way a plain
//! assignment does. A top-level simple command expands its words in the forked
//! launch child, so the write lands in the child's copy of the state and dies
//! there at `execve`. The recorder arms for that one expansion, the arm appends
//! each write it makes, and the child reports them over the same capture socket
//! that carries `$_` — the report-back architecture [`crate::last_arg`] already
//! uses — one message per write, tagged `:=`.
//!
//! The recorder is armed for the plain launch only, so every other context keeps
//! its transient write: pipeline stages, `$( … )`, backticks, subshells and
//! background jobs are subshells in bash too, and their `:=` writes never reach
//! the parent's state. What the parent applies, it applies through
//! [`ShellState::set_var`] with the same shell-boundary trace its own `:=` arm
//! writes, so the idiom answers bash's value and the trap boundary sees it — traps
//! run after the launch is reaped.
//!
//! The parent drains the tail of the socket only while it owns it: with no
//! captures on the command line the reports are the whole tail, and EOF — the
//! child's socket end closes at its exit or exec — ends the drain. When the
//! command does carry captures the capture loop is the sole reader of the tail, so
//! it offers each message to [`consume`] and matches only the tags left over.
//!
//! A `:=` arm that bails mid-expansion (an unbound name inside a word under
//! `set -u`) has written the names before the bail; the channel reports only
//! completed expansions, and bash's non-interactive exit makes the difference
//! unobservable from a `-c` run.

// mutants: -C --lib -- -E 'test(/^state::/)'

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use sys::fork_cell::ForkCell;
use sys::{ImportedStr, Origin, ShortCStr, Trace};

use crate::capture::Capture;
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

/// Apply the reports the child left on the socket, after `$_` was read — the
/// child sends `$_` first, so the order is preserved. `captures` is the command's
/// own capture list: with no captures the reports are the whole tail and EOF ends
/// the drain; with captures the capture loop reads the tail and offers each
/// message to [`consume`].
pub(crate) fn drain(
    sock: &sys::LocalFd,
    child_pid: sys::Pid,
    captures: &[Capture],
    state: &mut ShellState,
) -> Result<(), Report<LaunchError>> {
    if captures.is_empty() {
        while let Some(write) = socket::recv(sock, child_pid)? {
            apply(state, write);
        }
    }
    Ok(())
}

/// Commit one report the capture loop has already received, if its tag is ours;
/// `false` means the tag belongs to a slot, and the loop keeps it. The read error
/// is the launch channel's own [`LaunchError`]: the capture site names its frame
/// at the call (§4.5).
pub(crate) fn consume(
    fd: &sys::LocalFd,
    tag: &[u8],
    state: &mut ShellState,
) -> Result<bool, Report<LaunchError>> {
    let consumed = tag == TAG;
    if consumed {
        apply(state, socket::read(fd)?);
    }
    Ok(consumed)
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
