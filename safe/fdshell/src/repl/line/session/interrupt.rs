// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The session's half of the interrupt (task #645): the map *binds* the byte, the **trap table**
//! decides, and the caret is the shell's echo because raw mode took the kernel's.
//! [`crate::interrupt`] owns that policy — the decision as data, the bytes it owes, the safe point —
//! and this file is the road the *typed* key takes: the decision, the bytes, the restore, the safe
//! point, in that order (LESSONS: "A prompt session owns raw mode, the echo and the poll — every
//! exit restores (task #643)": never a trap child before the restore). The prompt is over, and the
//! line it hands on is empty — bash abandons the typed text and re-prompts (measured on this host
//! 2026-11-25), so `read_line` answers `true` with nothing in the accumulator and the caller prompts
//! again.
//!
//! The other road — a *delivered* signal, whose blocked read answers the interruption — is run by
//! the site that owns the syscall ([`crate::interrupt::at_prompt`]), the only place the errno is
//! visible; it is the same three steps less the restore, and it does not end the prompt. Both roads
//! read the decision from the same place, and the rows here pin the order of this one.

use error_stack::Report;

use crate::app::AppError;
use crate::interrupt::Decision;
use crate::repl::line::session::Run;
use crate::repl::line::session::deliver::Ended;

/// The typed key's answer, in the order the existing rules demand: `Silent` adds no byte at all —
/// the key is bound and the answer is nothing (bash measures exactly this) — and the loop keeps
/// sourcing. `Struck` writes the caret and the newline while raw mode still owns the screen,
/// restores, and only then asks the policy for the safe point.
pub(crate) fn answer(run: &mut Run<'_>) -> Result<Ended, Report<AppError>> {
    let decision = run.seams.decision;
    if decision == Decision::Silent {
        return Ok(Ended::Keep);
    }
    (run.seams.write)(crate::interrupt::echo(decision))?;
    run.restore()?;
    (run.seams.interrupt)(decision)?;
    Ok(Ended::Interrupted)
}
