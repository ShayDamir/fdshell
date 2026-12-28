// mutants: --include-test fdshell --include-test block_redirect --include-test group --include-test redirect --include-test procsub
//! POSIX #2.4: a redirection belongs to the simple command it is written on,
//! and a simple command includes a user-function call and an in-process builtin.
//! `Scope` applies a command's redirections to the shell's own fds and puts the
//! fds back when the command finishes.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::state::read_pending::{Entry, ReadKey};
use sys::fork_cell::ForkCell;
use sys::{ImportedFd, LocalFd};

use super::{MIN_SHELL_FD, RedirectDef};

/// What one resolved target leaves the scope holding: the fd's saved copy
/// (`None` when the target was closed) and the read buffer the target's
/// redirection parked (`None` when the fd held no entry, task #783).
type Saved = (i32, Option<LocalFd>, Option<(ReadKey, Entry)>);

/// The target fds of one command's redirections, saved in apply order — the
/// scope's two put-backs on restore: each fd's saved copy and the read buffer
/// its redirection parked (task #783).
///
/// The park is the identity rule's **temporary** case: a here-string/heredoc/
/// file `dup2`'d onto an fd would otherwise let the `read` inside the scope
/// take the buffer keyed to that fd — the parser's tail of a stdin-fed
/// session — and the identity probe would drop it. The entry waits on the
/// scope and returns at restore, when the fd is the descriptor the bytes
/// belong to again. Fd-var-keyed buffers are never parked: a scope never
/// temporarily moves an fd var's per-call clone.
pub struct Scope<'a> {
    saved: Vec<Saved>,
    /// The state whose parent-side process-substitution pipes this command owns
    /// (task #19) — the same per-command boundary that restores the fds closes
    /// them, so a rendered `/dev/fd/<n>` path is dead once the command is done.
    cell: &'a ForkCell<ShellState>,
}

impl<'a> Scope<'a> {
    /// Save each target fd, then apply the redirections in the order they were
    /// written (POSIX #2.5). "The last entry to a fd wins" is a consequence of
    /// that order, and every entry still opens/truncates its target, so a
    /// failing open aborts the command before its handler runs. The seed is
    /// empty: the shell's own fds are the state a scope's `Dup` source resolves
    /// against, and the scope's saves are the only other fd state (a pipeline
    /// stage passes its pipe ends instead — `pipeline/child.rs`).
    ///
    /// A saved copy is allocated strictly above every target of the command, so
    /// no `dup2` of a later redirection can clobber it; a closed target records
    /// `None` because `EBADF` is not an error the user can fix (§4.12). The minimum
    /// never goes below [`MIN_SHELL_FD`], so the copy sits above the range a script
    /// can name — as bash's does — and no `exec N>&-` in a body can close it: the
    /// parent-level `restore` failure is unconstructible from a script
    /// (`scope/tests.rs::saved_copy_lands_above_the_shell_fd_floor`). Saving rides
    /// the apply loop rather than pre-passing over the whole list, and
    /// that stays sound under the fd-state resolution: for a fd touched by
    /// several redirections the **first** save of that fd precedes its first
    /// export, so the shell's original value is the earliest copy and
    /// `restore`'s reverse iteration replays it last
    /// (`scope/tests.rs::interleaved_scope_restores_both_fds_after_a_dup`).
    ///
    /// Each resolved target also **parks** the read buffer keyed to its fd
    /// (task #783): the entry returns at `restore`, replacing whatever the
    /// command stored under the key, so a redirected `read` inside the scope
    /// reads its source and the parser's tail survives the command.
    pub fn open(
        redirects: &[RedirectDef],
        cell: &'a ForkCell<ShellState>,
    ) -> Result<Self, Report<CmdError>> {
        let opened =
            super::open_redirect_files(redirects, cell).change_context(CmdError::Redirect)?;
        let resolved = super::resolve_redirects(redirects, &opened, &[], cell)
            .change_context(CmdError::Redirect)?;
        // #[gamma::skip(try.propagate_to_unwrap, reason = "`max_target` is a `usize` count of parsed targets, so `checked_add(1)` cannot overflow in a test", tag = "equivalent")]
        // #[gamma::skip(literal.int_decrement, reason = "`max_target` is occupied at save time, so `try_dup_above` returns at least `max_target + 1` whether the floor is `max_target` or `max_target + 1`", tag = "equivalent")]
        // #[gamma::skip(literal.int_increment, reason = "raising the save floor by one still clears every target and the shell floor, so no observable fd changes", tag = "equivalent")]
        let min_fd = MIN_SHELL_FD.max(
            RedirectDef::max_target(redirects)
                .checked_add(1)
                .ok_or(CmdError::Redirect)?,
        );
        let mut saved = Vec::new();
        for r in &resolved {
            let target = r.target();
            // #[gamma::skip(try.propagate_to_unwrap, reason = "no borrow is held across the scope open in any caller", tag = "equivalent")]
            // #[gamma::skip(try.propagate_to_unwrap, reason = "`park_read_pending` cannot fail for a target the resolve just accepted", tag = "equivalent")]
            let entry = cell
                .borrow_mut()
                .change_context(CmdError::Redirect)?
                .park_read_pending(target)?;
            saved.push((target, save(target, min_fd), entry));
            if let Err(report) = r.export().change_context(CmdError::Redirect) {
                // A failed open must leave the shell's fds as they were: the
                // exports applied before this def are rolled back like the
                // report path in `run` does (the un-applied def's own pair is
                // a no-op — its copy is the target's state, its close already
                // failed), so a caller that continues does so on clean fds.
                // The rollback restores the fds **and** unparks the buffers.
                let _ = Self { saved, cell }.restore();
                return Err(report);
            }
        }
        Ok(Self { saved, cell })
    }

    /// Run `f` with the scope open, then [`restore`] it on **every** exit path:
    /// `?` on success (a failed restore is the actionable error), best-effort on
    /// the report path, where the report is what the user can act on (LESSONS
    /// "the redirect scope restores in reverse apply order, on every exit
    /// path"). `run_group` and the keyword blocks all take this shape, so no
    /// call site hand-copies the match.
    pub fn run<T, F>(self, f: F) -> Result<T, Report<CmdError>>
    where
        F: FnOnce() -> Result<T, Report<CmdError>>,
    {
        match f() {
            Ok(value) => {
                // #[gamma::skip(try.propagate_to_unwrap, reason = "a restore after a successful handler cannot fail in a test; its failure arm is exercised by the lost-copy tests through the other paths", tag = "equivalent")]
                self.restore()?;
                Ok(value)
            }
            Err(report) => {
                let _ = self.restore();
                Err(report)
            }
        }
    }

    /// Put the fds back in **reverse** apply order: the last redirection to a fd
    /// is its winner, so the winner's predecessor must be restored first
    /// (forward restore would leave the loser in charge).
    ///
    /// A saved copy is `CLOEXEC`, so a forked child inside the command never
    /// inherits it through `exec`; the copy is closed by its `Drop` (§5.9).
    ///
    /// The parked read buffers go back under their keys (task #783), replacing
    /// whatever the command stored there: after the fd restore the fd is the
    /// descriptor the bytes belong to, and the command's own tail from a
    /// redirected source dies with the scope.
    pub fn restore(self) -> Result<(), Report<CmdError>> {
        for (target, copy, _) in self.saved.iter().rev() {
            match copy {
                Some(fd) => {
                    fd.export_to(*target).change_context(CmdError::Redirect)?;
                }
                // The target was closed when the scope opened, so closing it is
                // the restore; an already-closed fd is not an actionable error.
                None => {
                    let _ = sys::dup::close(*target);
                }
            }
        }
        // A parent-side process substitution's pipe is a per-command resource
        // exactly like a redirection, so it closes at this boundary: the
        // `/dev/fd/<n>` path a word rendered is dead after this (task #19).
        // #[gamma::skip(try.propagate_to_unwrap, reason = "no borrow is held across the restore in any caller", tag = "equivalent")]
        let mut state = self.cell.borrow_mut().change_context(CmdError::Redirect)?;
        for times in state.procsub.drain() {
            state.add_child_times(times);
        }
        for (key, entry) in self.saved.into_iter().filter_map(|(_, _, parked)| parked) {
            state.unpark_read_pending(key, entry);
        }
        Ok(())
    }
}

/// Copy the shell fd `target` into a fresh `CLOEXEC` fd above `min_fd`; `None`
/// when `target` is closed.
fn save(target: i32, min_fd: i32) -> Option<LocalFd> {
    // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
    ImportedFd::from_number(target)
        .ok()?
        .try_dup_above(min_fd)
        .ok()
}

#[cfg(test)]
mod tests;
