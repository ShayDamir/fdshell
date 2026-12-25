// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::history_cmd::/) | test(/^history::commands::/) | binary(history)'

//! The two list actions the command layer runs (task #649): the listing and the delete,
//! each measured against bash 5.3.20 on this host — the listing's numbering is #644's, and
//! `-d` takes displayed numbers with `-N` counting back from the end.

use error_stack::{Report, ResultExt};

use crate::error::cmd::history::HistoryError;
use crate::history;
use crate::history::commands;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::display;

/// The listing, to standard output; a failed write is the command's (the `jobs` precedent).
pub(crate) fn list(
    cell: &ForkCell<ShellState>,
    count: Option<usize>,
) -> Result<(), Report<HistoryError>> {
    let list = history::snapshot(cell);
    let start = match count {
        None => 0,
        Some(count) => list.len().saturating_sub(count),
    };
    let mut buf = alloc::vec::Vec::new();
    for (n, entry) in list.iter().enumerate().skip(start) {
        display::line(n + 1, entry, &mut buf)?;
        sys::OUT
            .write_all(&buf)
            .change_context(HistoryError::WriteOut)?;
    }
    Ok(())
}

/// `-d START END`, both ends inclusive, deleted from the far end so the near one stays put
/// (measured: `-d 2-3` removes both, `-d -1` counts back from the end).
pub(crate) fn delete(
    cell: &ForkCell<ShellState>,
    start: i64,
    end: i64,
) -> Result<(), Report<HistoryError>> {
    let len = history::snapshot(cell).len();
    let (first, last) = (resolve(start, len)?, resolve(end, len)?);
    for index in (first.min(last)..=first.max(last)).rev() {
        commands::delete(cell, index);
    }
    Ok(())
}

/// One `-d` position as a list index: `N` is the displayed number, `-N` counts back from
/// the end, and `0` or anything past the end is the out-of-range message (measured). `0`
/// folds into the negative arm (`len + 0`) and lands on the bounds guard; the sign is a
/// predicate because the equality case is the no-op — no test can split a `>` mutant
/// (rule 16, the `history/expand/event.rs` shape).
fn resolve(offset: i64, len: usize) -> Result<usize, Report<HistoryError>> {
    let index = if offset.is_positive() {
        offset - 1
    } else {
        i64::try_from(len).unwrap_or(0) + offset
    };
    usize::try_from(index)
        .ok()
        .filter(|index| *index < len)
        .ok_or_else(|| Report::new(HistoryError::OutOfRange { pos: named(offset) }))
}

/// The position as the message names it: the number as typed. An `i64` renders to
/// at most 20 bytes, so `sys::format!` builds it **inline** — no `Vec` and no
/// `String` for a value the message always fits.
fn named(offset: i64) -> ShortCStr {
    sys::format!("{offset}").unwrap_or(c"0".into())
}
