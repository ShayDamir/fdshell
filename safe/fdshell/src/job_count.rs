// mutants: -C --lib -- -E 'test(/^job_count::/)'

//! `$JOBS`: the count of background jobs the shell still **records**, in a
//! plain decimal — the number the decorator protocol consumes (`--jobs=<n>`).
//! The name spells the protocol flag, and no bash-compat claim is made for it:
//! bash has no `$JOBS` at all, and fish's `STARSHIP_JOBS` / bash's
//! `STARSHIP_NUM_JOBS` are hook-local names the init script computes itself,
//! because neither shell maintains the count. fdshell does maintain it
//! (`state.jobs`), so this is a shell-maintained supplier like `$CMD_DURATION`
//! and `$KEYMAP`.
//!
//! The count is the number of jobs **recorded** in the two tables,
//! `named_len() + anon_len()`: a pure length computation, no syscall and no
//! side effects, so it never probes a pidfd the way `Jobs::list()` does (its
//! stop probe consumes changes). The write sits in `read_input` **after**
//! `job_control::notify::before_prompt`, which in monitor mode — the
//! interactive default — reaps terminated jobs at the boundary first, so a
//! default interactive prompt counts live jobs, stopped jobs included. With
//! `set +m` the reap does not happen, so a finished-but-unreported job still
//! counts until `jobs` or `wait` reports it — exactly what the `jobs`
//! listing shows (`Terminated` rows stay until reported), so the supplier is
//! consistent with the shell's own model of "recorded".
//!
//! The write is the store row only — no export row (the `$CMD_DURATION` /
//! `PIPESTATUS` precedent): the consumer is the prompt layer's expansion, and
//! the init script passes the value on as an argument. A user assignment wins
//! until the next boundary and is then repopulated, and `unset JOBS` is
//! repopulated the same way (the winsize/`CMD_DURATION` refill rule).
//! Non-interactive runs (`-c`, script files) never enter `read_input`, so
//! they never write it. Unlike `$CMD_DURATION` there is no first-prompt gap:
//! the write precedes the first `PS1` expansion.

use error_stack::{Report, ResultExt};

use sys::ImportedStr;
use sys::fork_cell::ForkCell;

use crate::app::AppError;
use crate::state::ShellState;

/// The prompt boundary's one write, [`crate::repl::run`]'s `read_input` after
/// `job_control::notify::before_prompt` and before it draws the primary
/// prompt: the value is complete before `PS1` expands and before
/// `PROMPT_COMMAND` runs, which is what makes it readable *by* the hook (the
/// `$CMD_DURATION` rule). The borrow ends inside this call — there is no
/// syscall here, so nothing is held across one. A decimal number formats
/// NUL-free, so the failure `sys::format!` reports is not reachable here.
pub(crate) fn write(cell: &ForkCell<ShellState>) -> Result<(), Report<AppError>> {
    let mut state = cell.borrow_mut().change_context(AppError::Borrow)?;
    let count = state.jobs.named_len() + state.jobs.anon_len();
    let Ok(value) = sys::format!("{count}") else {
        return Ok(());
    };
    state.set_var(c"JOBS".into(), ImportedStr::shell(value));
    Ok(())
}

#[cfg(test)]
mod tests;
