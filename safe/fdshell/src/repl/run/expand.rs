// mutants: -C --lib -C --test -C repl -C --test -C trap -C --test -C history -- -E 'binary(repl) | binary(trap) | binary(history)'

//! The REPL's history-expansion step (task #21), between the read and `PS0`: the gate is the
//! option (the seed sets it for an interactive shell only, so a script, a pipe and a `-c` run never
//! expand — measured), the list is the history as it stands when the line finished being read, and
//! the answer is the line to run. Measured order (bash 5.3.9 on this host, 2026-11-30): prompt,
//! read, the print of a line that **changed** — on stderr, before `PS0` —, `PS0`, the record, the
//! counter, the run. A designator that finds nothing answers its message and runs nothing: no
//! record, no counter move, `$?` keeps its old value — which is why the caller skips the input.
//!
//! Two shapes the tests own: the gate's borrow ends before the list is read (no borrow is held
//! across another reader — the LESSONS rule), and the print happens on the failure path too, because
//! bash prints each line as it reads it, so an earlier line's print precedes a later line's message
//! (the pure layer's buffer is pinned in
//! `history/expand/tests.rs::a_failure_names_the_designator_and_keeps_the_print`, and the end-to-end
//! order in `tests/history.rs::a_failing_line_keeps_the_print_of_the_line_before`).

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::history;
use crate::options::HISTEXPAND;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText};

/// The step between the read and `PS0`: `Ok(text)` is the line to run — the expanded one when
/// something expanded, the input as read when nothing did; `Err` is a designator that found nothing,
/// and the caller prints the report (it names the designator as typed) and runs nothing.
pub(crate) fn step(
    cell: &ForkCell<ShellState>,
    text: ScriptText,
) -> Result<ScriptText, Report<CmdError>> {
    let on = {
        let state = cell.borrow().change_context(CmdError::Never)?;
        state.options & HISTEXPAND != 0
    };
    if !on {
        return Ok(text);
    }
    let list = history::snapshot(cell);
    let input = text.as_bytes().change_context(CmdError::Never)?;
    let mut printed: Vec<u8> = Vec::new();
    let answer = match history::expand(input, &list, &mut printed) {
        Ok(answer) => answer,
        Err(report) => {
            flush(&printed);
            return Err(report);
        }
    };
    flush(&printed);
    match answer {
        Some(expanded) => Ok(ScriptText::new(
            expanded,
            Position::new(1, 1),
            Origin::Stdin,
        )),
        None => Ok(text),
    }
}

/// The print of every line the pure layer changed, on the print stream. It runs on the failure path
/// too, before the caller reports the failure — bash prints each line as it reads it, so a line that
/// had already changed keeps its print.
fn flush(printed: &[u8]) {
    if !printed.is_empty() {
        let _ = sys::ERR.write_all(printed);
    }
}
