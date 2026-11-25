// mutants: -C --lib -C --test -C repl -C --test -C trap -C --test -C ignoreeof -- -E 'test(/^interrupt::/) | binary(repl) | binary(trap) | binary(ignoreeof)'

//! The `SIGINT` policy task #645 asks for: the disposition an interactive shell installs, the
//! **trap table's** answer for the interrupt, and the safe point at which that answer runs.
//!
//! Bash installs its own handler for an interactive shell, which is why a *delivered* `SIGINT`
//! does not kill it (measured on this host 2026-11-25: caret, newline, prompt back, shell alive).
//! So does fdshell — and only on the interactive path: a non-interactive shell keeps the
//! kernel's own action, exactly as bash does (the `-c` rows in `tests/trap.rs` measure that
//! half, and `seeded_ignored_on_entry` still reads the disposition at startup, before any of
//! this runs).
//!
//! The answer is the table's, read as **data** — the LESSONS recipe behind "the deferred trap
//! executor is the only runner; handlers flag, tables store (task #585)": [`decision`] answers
//! from `state.trap_at(SIGINT)` with no syscall, so every row of the table is pinnable
//! in-process. [`echo`] is the same answer as the bytes owed: silence under `trap '' INT`, the
//! caret and the newline otherwise — the caret is the **shell's** echo because the prompt
//! session's raw mode took the kernel's, and the newline is the session's own byte (task #643).
//!
//! [`strike`] is the safe point, and both roads reach it: the Ctrl+`C` byte, and a *delivered*
//! signal whose handler flagged it and whose blocked read answered `EINTR` (no `SA_RESTART`, so
//! the wiring resumes and asks here — the `read`/`poll` rule task #581 measured for the
//! builtins). The raise goes through the handler, the deferred executor runs whatever the table
//! holds, and only then is `$?` set — the runner restores the number it was invoked with (the
//! existing rule), so the 130 belongs here and not in the trap layer. README owns the wording.

use core::fmt::Write;

use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::signal::Action;
use sys::signalfd::SIGINT;

use crate::app::AppError;
use crate::state::{ShellState, TrapDisposition};

/// What the trap table answers for `SIGINT`, measured on this host (2026-11-25, bash 5.3.9):
/// the ignore form is silence — no caret, no newline, the line continues — and both the default
/// and an action are a strike: caret, newline, and `$?` 130.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    /// `trap '' INT`: the key is bound and the answer is nothing at all.
    Silent,
    /// No entry, or an action: the caret, the newline, the action, and 128+`SIGINT`.
    Struck,
}

/// 128 + `SIGINT` — the number bash reports for the interrupt, measured with and without a trap
/// action (the runner restores the number it was invoked with, so an action's own status never
/// lands here; the set happens in [`strike`] for that reason).
const STRUCK_STATUS: i32 = 128 + SIGINT;

/// Install the disposition an interactive shell needs, at the site that already runs syscalls
/// (`repl/run.rs`'s `seed_state`, beside [`crate::winsize`]'s install). Recording is what keeps
/// the shell alive through a delivered `SIGINT`: the handler only flags, and the answer runs at
/// the safe point (LESSONS: "A real signal handler relies on glibc's `sigaction` to fill the
/// restorer (task #582)").
pub(crate) fn install_handler() {
    if let Err(report) = sys::signal::set_action(SIGINT, Action::Record) {
        let _ = writeln!(crate::io::Stderr, "{report:?}");
    }
}

/// The trap table's answer for `SIGINT`, read as data. A failed borrow is no news, so the answer
/// is the table's own default — bash's answer for an unregistered condition — which is the
/// `history::snapshot` recipe applied to a decision (no syscall here).
pub(crate) fn decision(cell: &ForkCell<ShellState>) -> Decision {
    let Ok(state) = cell.borrow() else {
        return answer(TrapDisposition::Default);
    };
    answer(state.trap_at(SIGINT))
}

/// The same answer as the **bytes** owed, so both roads echo one rule: silence under the ignore
/// form, the caret and the newline otherwise. The newline is the shell's own byte, rendered as
/// CRLF by the terminal's `ONLCR` — the accept newline's shape (task #643), written while the
/// session's raw mode still owns the screen.
pub(crate) fn echo(decision: Decision) -> &'static [u8] {
    match decision {
        Decision::Silent => b"",
        Decision::Struck => b"^C\n",
    }
}

/// The safe point, reached by both roads: raise the signal to self so the disposition does its
/// documented job — the handler flags it for the executor, an ignore discards it — then the
/// deferred executor (the only runner) runs whatever the table holds, and only then is `$?` set
/// for a strike (bash measures the number with and without an action).
pub(crate) fn strike(
    cell: &ForkCell<ShellState>,
    decision: Decision,
) -> Result<(), Report<AppError>> {
    sys::signal::kill(sys::env::getpid(), SIGINT).change_context(AppError::Never)?;
    let raised = crate::trap_exec::run_pending(cell).change_context(AppError::Never)?;
    // The prompt level owns no loop, so a control raised by an action has no consumer here —
    // bash's prompt-level trap cannot break a loop it is not inside either.
    let _ = raised;
    if decision == Decision::Struck {
        cell.borrow_mut()
            .change_context(AppError::Borrow)?
            .set_last_exit(STRUCK_STATUS);
    }
    Ok(())
}

/// The road a *delivered* signal takes, run by the site whose syscall answered the interruption
/// (task #585's rule: each site states its own policy, and the syscall site is the only place the
/// errno is visible — the header cites the LESSONS entry). The same three steps as the prompt
/// session's road in the same order, minus the restore that road asks for first: this one is still
/// inside raw mode, and the session restores at its own end. Nothing is redrawn here — bash redraws
/// its prompt, and the pin is the pty row's bounded action, not the layout.
pub(crate) fn at_prompt(cell: &ForkCell<ShellState>) -> Result<(), Report<AppError>> {
    let decision = decision(cell);
    sys::OUT
        .write_all(echo(decision))
        .change_context(AppError::Read)?;
    strike(cell, decision)
}

/// The table's answer as a decision, so the mapping is pinnable in-process on data alone
/// (the LESSONS recipe: the state is data a unit test reaches in-process, so the policy rows need
/// no tty and no filesystem).
fn answer(disposition: TrapDisposition) -> Decision {
    match disposition {
        TrapDisposition::Ignore => Decision::Silent,
        TrapDisposition::Default | TrapDisposition::Action(_) => Decision::Struck,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
