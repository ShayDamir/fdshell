// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The geometry the redraw lays out against: the display width of the buffer, the
//! `(row, column)` a cursor index sits at, the pending wrap, and the screen width
//! itself. The width of a unit is the prompt width module's own answer
//! (`unit_width`) — the same question the prompt asks, so the two layers cannot
//! disagree about where a column is.
//!
//! A line whose display width exceeds the screen width occupies
//! `ceil(width / screen_width)` rows, and the last column of a row counts as the
//! **pending wrap**: the cursor is already on the next row. Both fall out of one
//! division, and the boundary is measured — at exactly 80 columns bash has the
//! cursor on the row below (2026-11-24), and the row pins it.
//!
//! [`usable_width`] is the rule #643 and #646 call too: a fresh pty's
//! `TIOCGWINSZ` answers `0x0` (LESSONS: "A pty's termios baseline is host state,
//! so pins are deltas against a snapshot"), and bash still wraps at **80** columns
//! on a `0x0` pty — measured, so a zero size is never a zero-width layout.

use crate::repl::line::editor::buffer::Unit;
use crate::repl::prompt::width::unit_width;

/// The columns a zero-size terminal answers, measured against bash.
const DEFAULT_COLUMNS: u16 = 80;

/// The width to lay out on: the terminal's column count, or the 80-column
/// fallback when the terminal answers `0` (`TIOCGWINSZ` on a fresh pty).
pub(crate) fn usable_width(winsize_cols: u16) -> usize {
    usize::from(if winsize_cols == 0 {
        DEFAULT_COLUMNS
    } else {
        winsize_cols
    })
}

/// The display width of the units before `index`, without the prompt.
pub(crate) fn width_before(units: &[Unit], index: usize) -> usize {
    units
        .iter()
        .take(index)
        .map(|unit| unit_width(unit.bytes()))
        .sum()
}

/// Where the cursor sits once the units before `index` are on the screen: the
/// prompt's display width plus theirs, read as `(row, column)` at the screen
/// width — which is also the pending wrap, since a full row of columns leaves the
/// cursor on the row below. `screen_width` is [`usable_width`]'s answer, never 0.
pub(crate) fn cursor_position(
    units: &[Unit],
    index: usize,
    prompt_width: usize,
    screen_width: usize,
) -> (usize, usize) {
    let total = prompt_width + width_before(units, index);
    (total / screen_width, total % screen_width)
}

/// The rows the erase has to walk when the display got shorter: the row the old
/// display's end sits on, minus the row the new display's end sits on. Every row
/// in between was filled by the old display, so each is erased whole.
pub(crate) fn extra_rows(
    new_width: usize,
    old_width: usize,
    prompt_width: usize,
    screen_width: usize,
) -> usize {
    let new_row = (prompt_width + new_width) / screen_width;
    let old_row = (prompt_width + old_width) / screen_width;
    old_row.saturating_sub(new_row)
}
