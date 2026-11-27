// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The primitives the emitter composes, and the two shapes built from them: the
//! movement between two display positions, and the erase of what a reprint left
//! behind. Every one of these bytes is what bash emits on this host, and each is
//! understood by every ANSI terminal — insert-char and delete-char are the pair a
//! dumb terminal may lack, which is why no shape here uses them (see
//! [`crate::repl::line::editor`]).
//!
//! Movement uses the row moves for the rows between (each keeps the column), then
//! `\r` and the rights rightward and `\x08` leftward — bash's own shapes on this
//! host, without its cost optimizer. The erase covers the leftover row by row,
//! because erase-eol answers only one row. The clear is the one whole-screen
//! primitive, and the redraw that follows it is the ordinary full repaint: the clear
//! empties the screen, the repaint refills it with the prompt, the buffer and the
//! cursor (task #645).

use alloc::vec::Vec;

use crate::repl::line::editor::buffer::Buffer;
use crate::repl::line::editor::redraw::shown::Shown;
use crate::repl::line::editor::screen;

/// Cursor left one column: bash's `cub1` on this host.
pub(crate) const BACK: &[u8] = b"\x08";
/// Cursor right one column: bash's `cuf1`.
pub(crate) const RIGHT: &[u8] = b"\x1b[C";
/// One row up.
pub(crate) const UP: &[u8] = b"\x1b[A";
/// One row down.
pub(crate) const DOWN: &[u8] = b"\x1b[B";
/// The start of the row.
pub(crate) const ROW_START: &[u8] = b"\r";
/// Erase to the end of the row: bash's `dl`.
pub(crate) const ERASE_EOL: &[u8] = b"\x1b[K";
/// Clear the screen: this box's terminfo `clear` for `xterm-256color` answers exactly
/// these two primitives — home the cursor, erase the whole screen — both ANSI-standard,
/// which is why they join the hardcoded set (LESSONS: "The editor hardcodes its byte
/// primitives because the crate has no terminfo, so bash is the layout oracle
/// (task #642)"). bash emits the same two for Ctrl+`L` on this host, measured 2026-11-25.
pub(crate) const CLEAR: &[u8] = b"\x1b[H\x1b[2J";

/// Movement between two display positions: the rows between with the row moves,
/// then the column — `\r` and the rights rightward, the lefts leftward. The row
/// direction is asked as a predicate (CATCHING_MUTANTS rule 16/30): the equality case
/// is the no-op (the walk covers `abs_diff` rows, so it runs nothing), and a site with
/// no operator there carries the two real directions without a family no test can reach.
pub(crate) fn movement(from: (usize, usize), to: (usize, usize)) -> Vec<u8> {
    let mut out = Vec::new();
    let row_move = if to.0.cmp(&from.0).is_gt() { DOWN } else { UP };
    for _ in 0..to.0.abs_diff(from.0) {
        out.extend_from_slice(row_move);
    }
    if to.1 > from.1 {
        out.extend_from_slice(ROW_START);
        for _ in 0..to.1 {
            out.extend_from_slice(RIGHT);
        }
    }
    for _ in 0..from.1.saturating_sub(to.1) {
        out.extend_from_slice(BACK);
    }
    out
}

/// The erase, when the display got shorter: erase-eol where the printing left the
/// cursor, then every further row the old display filled, whole. It answers the
/// position it ended at, which is where the final movement starts.
pub(crate) fn erase(
    shown: &Shown,
    buffer: &Buffer,
    prompt_width: usize,
    screen_width: usize,
    out: &mut Vec<u8>,
    mut at: (usize, usize),
) -> (usize, usize) {
    let new_width = buffer.display_width();
    let old_width = shown.display_width();
    if old_width <= new_width {
        return at;
    }
    out.extend_from_slice(ERASE_EOL);
    for _ in 0..screen::extra_rows(new_width, old_width, prompt_width, screen_width) {
        out.extend_from_slice(ROW_START);
        out.extend_from_slice(DOWN);
        out.extend_from_slice(ERASE_EOL);
        at = (at.0 + 1, 0);
    }
    at
}
