// mutants: -C --lib -C --test -C repl -- -E 'test(/^completion::/) | binary(repl)'

//! The list block the editor prints on the repeat Tab: every entry padded to the
//! **longest + 2** columns — readline's `print_match_list` rule, measured on this box
//! (2026-11-24) — laid out over rows of the screen width the editor already carries
//! (bash's 80-column fallback for a `0x0` pty, so a zero size is never a zero-width
//! layout), with each row ended by `\r\n`. bash's per-entry `ESC[0m ESC[K` is its own
//! colored-completion machinery and is not part of the shape.
//!
//! A list that fits one row is filled left to right, exactly as measured. One that needs
//! more rows is read **down each column** before the next column begins, and the rows and
//! columns are the ones readline computes from what fits: measured at 80 columns with
//! twelve entries, two rows of six answer `aa10 aaa1 aaa3 aaa5 aaa7 aaa9` then
//! `aa11 aaa2 aaa4 aaa6 aaa8 longword` — which is what the row pins, bytes and all.

use alloc::vec::Vec;

use crate::repl::prompt::width::unit_width;

/// The spaces behind an entry: readline's column padding, measured as longest + **2**.
const PAD: usize = 2;

/// The end of a row of the list.
const ROW_END: &[u8] = b"\r\n";

/// The list block as the terminal sees it, `screen_width` columns wide — the editor's
/// own width, which [`crate::repl::line::editor::screen`] guarantees never `0`.
pub(crate) fn bytes(entries: &[Vec<u8>], screen_width: usize) -> Vec<u8> {
    let column = entries
        .iter()
        .map(|entry| unit_width(entry))
        .max()
        .unwrap_or(0)
        + PAD;
    let per_row = (screen_width / column).max(1);
    let rows = entries.len().div_ceil(per_row).max(1);
    let cols = entries.len().div_ceil(rows);
    let mut out = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            if let Some(entry) = entries.get(col * rows + row) {
                out.extend_from_slice(entry);
                out.extend(core::iter::repeat_n(b' ', column - unit_width(entry)));
            }
        }
        out.extend_from_slice(ROW_END);
    }
    out
}
