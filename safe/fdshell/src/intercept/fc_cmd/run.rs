// mutants: --include-test fdshell --include-test history

//! The read-back loop of `fc` (task #649), measured against bash 5.3.20 on this host: each
//! line the editor left is echoed to **stderr** as it is read, then history-expanded,
//! recorded as **one entry per line** and run — the order the measurement shows (an edited
//! `echo !!` expanded against the entry the line before it recorded). The last edited
//! command's status is the command's, and an edited line whose designator finds nothing
//! prints its message and the loop goes on (measured: the following line still ran). An edit
//! that leaves **nothing** to run leaves the status alone, so the caller answers rc 0.
//!
//! The per-line path is the REPL's own: [`crate::repl::run::expand::step`] for the
//! expansion, [`crate::history::record`] for the entry, and `run_script` under `nest::deeper`
//! so the nesting cap covers it — the `eval` shape (`intercept/eval_cmd.rs`).

use core::fmt::Write;
use error_stack::Report;

use crate::error::cmd::CmdError;
use crate::error::cmd::fc::FcError;
use crate::history;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText, ShortCStr, ShortCStrError};

/// Every line of the edited file, in order: echo, expand, record, run. The answer is whether
/// any line ran — an empty edit leaves `$?` where the previous command left it, and the
/// caller answers rc 0 instead (measured: `false` then `fc` with an empty edit → rc 0).
/// The text is the fd-validated re-read (task #848): a refused re-read is `TempRead`, rc 1,
/// and nothing runs.
pub(crate) fn back(
    temp: &super::edit::Temp,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<FcError>> {
    let text = super::edit::read(temp)?;
    let mut ran = false;
    for line in text.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        one(line, cell);
        ran = true;
    }
    Ok(ran)
}

/// One edited line through the REPL's own three steps; a designator that finds nothing
/// prints its report and the loop goes on, as bash does.
fn one(line: &[u8], cell: &ForkCell<ShellState>) {
    echo(line);
    let Ok(text) = text_of(line) else {
        return;
    };
    let text = match crate::repl::run::expand::step(cell, text) {
        Ok(text) => text,
        Err(report) => {
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            return;
        }
    };
    history::record(cell, &text);
    let result = crate::nest::deeper(cell, CmdError::NestingTooDeep, || {
        crate::script::run_script(&text, cell)
    });
    if let Err(report) = result {
        let _ = writeln!(crate::io::Stderr, "{report:?}");
    }
}

/// The line as the text the expansion step and the run take.
fn text_of(line: &[u8]) -> Result<ScriptText, ShortCStrError> {
    let data = ShortCStr::from_slice(line)?;
    // gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: the position is nominal for an edited line; no oracle reads it; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_decrement, reason = "the position is nominal for an edited line; no oracle reads it", tag = "equivalent")]
    // gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: the position is nominal for an edited line; no oracle reads it; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_decrement, reason = "the position is nominal for an edited line; no oracle reads it", tag = "equivalent")]
    // gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: the position is nominal for an edited line; no oracle reads it; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "the position is nominal for an edited line; no oracle reads it", tag = "equivalent")]
    // gamma-equivalent: literal.int_increment on `Ok(ScriptText::new(data, Position::new(1, 1), Origin::Stdin))` -> `2`; invariant: the position is nominal for an edited line; no oracle reads it; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "the position is nominal for an edited line; no oracle reads it", tag = "equivalent")]
    Ok(ScriptText::new(data, Position::new(1, 1), Origin::Stdin))
}

/// The line on stderr, as bash echoes it at read time (measured).
fn echo(line: &[u8]) {
    let _ = sys::ERR.write_all(line);
    let _ = sys::ERR.write_all(b"\n");
}
