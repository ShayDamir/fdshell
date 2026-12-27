// mutants: --include-test fdshell --include-test history

//! The list's **file flags** (task #649): the writes and reads `history -w`/`-a`/`-r`/`-n`
//! make, and the boundary bookkeeping each owes. The entry policy stays in
//! [`crate::history`] — the read paths append through the bound like every other append.
//! Measured against bash 5.3.20 on this host:
//!
//! * `-w` writes the whole list and `-a` appends the entries from the boundary on, both
//!   under the cap the exit write uses; a failed open or write is the command's answer
//!   (measured: rc 1, no message from bash).
//! * `-w` over an **empty** list still touches the file — bash truncates or creates it at
//!   **0 bytes**, mode 0600 (measured) — while `-a` with nothing to append creates nothing
//!   (measured), so only the append shape takes the early return.
//! * `-a` **advances the boundary** to the end of the list, so a repeat carries only what
//!   came after (measured: three `-a` calls to one file leave bash's file with no duplicated
//!   line), and `-w` leaves it where it was.
//! * `-r` reads the whole file in as new entries and `-n` reads only the lines the file
//!   holds beyond the ones the startup read already brought — bash skips the file's first
//!   `history_read` **lines** (measured), so an entry holding a newline diverges from it
//!   the way the exit write's own count does (README).
//! * The read paths leave the boundary where the startup read left it (measured: `-r` then
//!   `-a` appended from there).

use alloc::sync::Arc;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::cmd::history::HistoryError;
use crate::history;
use crate::history::file;
use crate::history::persist;
use crate::history::policy;
use crate::history::vars;
use crate::state::ShellState;

/// `history -w` / `-a`: the whole list, or the entries from the boundary on, under the
/// file cap. bash is silent about the exit write (README); an explicit flag answers a
/// failed write with rc 1 (measured), which is what this report carries. An empty list still
/// touches the file under `-w` (bash truncates it to 0 bytes) and leaves it alone under
/// `-a` (bash creates nothing).
pub(crate) fn write_to(
    cell: &ForkCell<ShellState>,
    path: &ShortCStr,
    append: bool,
) -> Result<(), Report<HistoryError>> {
    let payload = {
        let Ok(state) = cell.borrow() else {
            return Ok(());
        };
        let lines = file::to_write(append, &state.history, state.history_read);
        if lines.is_empty() && append {
            return Ok(());
        }
        file::payload(&persist::cap_of(&state), &lines)
    };
    file::write(&path.export(), append, &payload)
        .change_context(HistoryError::Write { path: path.clone() })?;
    if append {
        advance(cell);
    }
    Ok(())
}

/// The append handed the boundary's entries over, so the boundary moves to the end of the
/// list: a repeat of `-a` then carries only what came after (measured).
fn advance(cell: &ForkCell<ShellState>) {
    if let Ok(mut state) = cell.borrow_mut() {
        state.history_read = state.history.len();
    }
}

/// `history -r` / `-n`: the file's lines in as new entries, `-n` skipping the lines the
/// startup read already brought. A file that cannot be read is the command's failure
/// (measured: rc 1), and the entries are bounded like every other append.
pub(crate) fn read_from(
    cell: &ForkCell<ShellState>,
    path: &ShortCStr,
    only_new: bool,
) -> Result<(), Report<HistoryError>> {
    let (entries, skip, bound) = {
        let Ok(state) = cell.borrow() else {
            return Ok(());
        };
        let bytes = file::read_all(&path.export());
        let Some(bytes) = bytes else {
            bail!(HistoryError::Read { path: path.clone() });
        };
        (
            file::entries(Arc::new(bytes), &policy::Bound::All),
            state.history_read,
            vars::histsize(&state),
        )
    };
    let start = if only_new { skip } else { 0 };
    let tail: Vec<ShortCStr> = entries.iter().skip(start).cloned().collect();
    absorb(cell, &tail, &bound)
}

/// The read entries into the list: the append, the bound, and the boundary left where the
/// startup read left it.
fn absorb(
    cell: &ForkCell<ShellState>,
    lines: &[ShortCStr],
    bound: &policy::Bound,
) -> Result<(), Report<HistoryError>> {
    if lines.is_empty() {
        return Ok(());
    }
    let Ok(mut state) = cell.borrow_mut() else {
        return Ok(());
    };
    let before = state.history.len();
    state.history.extend(lines.iter().cloned());
    bound.trim(&mut state.history);
    let after = state.history.len();
    state.history_read = history::shift_boundary(state.history_read, before, after);
    Ok(())
}
