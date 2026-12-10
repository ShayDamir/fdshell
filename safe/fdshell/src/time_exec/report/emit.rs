// mutants: -C --lib -C --test -C time -- -E 'test(/^time_exec::/) | binary(time)'

//! The report's stderr write: read the environment's `TIMEFORMAT`, render it
//! through the layouts, and warn on an invalid format character. The
//! diagnostic is a warning, not a `Report` error — §4.12: a failed report is
//! not user-fixable, so `emit` stays infallible and hands the inner's result
//! straight back.

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::state::ShellState;
use crate::warn;
use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::{Start, end, format};

/// Print the report to stderr and hand back the inner statement's result:
/// the status and control flow belong to the inner, the report is attached.
/// Infallible by design (§4.12): a failed stderr write is not user-fixable.
pub fn emit(
    posix: bool,
    start: &Start,
    cell: &ForkCell<ShellState>,
    result: Result<Option<LoopControl>, Report<CmdError>>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    let elapsed = start.elapsed(&end(cell));
    let fmt = timeformat(cell);
    match format::render(fmt.as_ref(), posix, elapsed.real, elapsed.user, elapsed.sys) {
        Ok(text) => {
            sys::ERR.write_all(&text).ok();
        }
        Err(bad) => warn::invalid_timeformat_char(bad),
    }
    result
}

/// The `TIMEFORMAT` value through the shared plain-name lookup: the strings
/// store, then the inherited environment — bash's `get_string_value` reads
/// both. The `ForkCell` borrow ends with this call: the other cell reads
/// (`end`, `start`) are separate statements, so none is held across it
/// (LESSONS: never hold a borrow across a re-borrowing call).
fn timeformat(cell: &ForkCell<ShellState>) -> Option<ShortCStr> {
    cell.borrow()
        .ok()?
        .var_value(&ShortCStr::from(c"TIMEFORMAT"))
        .cloned()
}

#[cfg(test)]
mod tests;
